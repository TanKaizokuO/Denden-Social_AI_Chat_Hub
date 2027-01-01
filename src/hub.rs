//! The window: tab bar, one web view per account, and everything the sites may ask for.

use crate::{
    accounts::Account,
    files::{self, Picker},
    ledger::{self, Ledger},
    setup::Setup,
    sites::{self, Dest, SITES, Site},
    store::Store,
    theme::Theme,
};
use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
use webkit6::{self as webkit, prelude::*};

/// A count that rises this soon after a page loads is old news, not a new message.
const SETTLE: Duration = Duration::from_secs(20);
/// Sites blink their titles, so a lower count must hold this long to be believed.
const BLINK: Duration = Duration::from_secs(3);
/// A pointer that rests on a tab this long is about to click it.
const REST: Duration = Duration::from_millis(120);
/// The next account loads after this many seconds, even when a page is still loading.
const TURN: u32 = 8;
/// A tab out of view this long gives its memory back.
const KEEP: Duration = Duration::from_secs(15 * 60);
/// How often to look for such tabs, in seconds.
const LOOK: u32 = 60;

struct Page {
    /// The account's id. Unlike its label, it never changes.
    id: String,
    site: &'static Site,
    label: RefCell<String>,
    notify: Cell<bool>,
    session: webkit::NetworkSession,
    tab: gtk::ToggleButton,
    tab_label: gtk::Label,
    menu: gtk::PopoverMenu,
    container: gtk::Box,
    icon: gtk::Stack,
    favicon: gtk::Image,
    badge: gtk::Label,
    asks: gtk::Box,
    body: gtk::Stack,
    status_title: gtk::Label,
    status_text: gtk::Label,
    retry: gtk::Button,
    view: RefCell<Option<webkit::WebView>>,
    /// Address and history of an unloaded tab, to carry on where it was.
    state: RefCell<Option<webkit::WebViewSessionState>>,
    /// When the tab was last on screen, or loaded ahead of that.
    left_at: Cell<Instant>,
    /// The login window the site opened last.
    popup: glib::WeakRef<gtk::Window>,
    loaded_at: Cell<Option<Instant>>,
    /// Address that failed to load. Reloading would do nothing, so load it again.
    failed_url: RefCell<Option<String>>,
    count: Cell<u32>,
    /// Highest count already announced since the tab was last looked at.
    announced: Cell<u32>,
    last_site_note: Cell<Option<Instant>>,
    notes: RefCell<Vec<webkit::Notification>>,
}

pub struct Hub {
    app: gtk::Application,
    window: gtk::ApplicationWindow,
    bar: gtk::Box,
    back: gtk::Button,
    stack: gtk::Stack,
    toast: gtk::Revealer,
    toast_text: gtk::Label,
    toast_open: gtk::Button,
    toast_file: RefCell<Option<PathBuf>>,
    toast_turn: Cell<u32>,
    tabs: gtk::Box,
    pages: RefCell<Vec<Rc<Page>>>,
    current: RefCell<Option<Rc<Page>>>,
    setup: RefCell<Option<Rc<Setup>>>,
    /// Profiles by account id. All first accounts share the one named "".
    sessions: RefCell<HashMap<String, webkit::NetworkSession>>,
    icons: Rc<RefCell<HashMap<&'static str, gdk::Texture>>>,
    settings: webkit::Settings,
    downloading: RefCell<HashSet<PathBuf>>,
    store: Store,
    theme: Theme,
    ledger: Ledger,
    picker: Picker,
}

impl Hub {
    pub fn new(app: &gtk::Application, wanted: Option<String>) -> Rc<Self> {
        let store = Store::open();
        // Again at the start: when it was tried at quit, WebKit may still have
        // been writing.
        if !store.removed().is_empty() && delete_removed(&store) {
            store.clear_removed();
        }
        let theme = Theme::new();

        let (width, height) = store.window_size();
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Denden")
            .icon_name(crate::APP_ID)
            .default_width(width)
            .default_height(height)
            .css_classes(["hub"])
            .build();

        let tool = |icon: &str, tip: &str, action: &str| {
            gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tip)
                .action_name(action)
                .css_classes(["tool"])
                .focus_on_click(false)
                .build()
        };
        let back = tool("go-previous-symbolic", "Back (Alt+Left)", "win.back");
        let reload = tool("view-refresh-symbolic", "Reload (Ctrl+R)", "win.reload");
        let bar = gtk::Box::builder().spacing(4).css_classes(["bar"]).build();
        bar.append(&back);
        bar.append(&reload);

        let stack = gtk::Stack::builder().vexpand(true).hexpand(true).css_classes(["page"]).build();

        let toast_text = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::Middle).build();
        let toast_open = gtk::Button::with_label("Open");
        let toast_box = gtk::Box::builder().spacing(12).css_classes(["toast"]).build();
        toast_box.append(&toast_text);
        toast_box.append(&toast_open);
        let toast = gtk::Revealer::builder()
            .child(&toast_box)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .visible(false)
            .build();
        let overlay = gtk::Overlay::builder().child(&stack).build();
        overlay.add_overlay(&toast);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&bar);
        root.append(&overlay);
        window.set_child(Some(&root));

        // Every tab is as wide as the widest one.
        let tabs = gtk::Box::builder().spacing(4).homogeneous(true).build();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&tabs)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .build();
        bar.append(&scroller);
        bar.append(&tool("list-add-symbolic", "Apps and accounts", "win.accounts"));

        let hub = Rc::new(Self {
            app: app.clone(),
            window,
            bar,
            back,
            stack,
            toast,
            toast_text,
            toast_open,
            toast_file: RefCell::default(),
            toast_turn: Cell::new(0),
            tabs,
            pages: RefCell::default(),
            current: RefCell::default(),
            setup: RefCell::default(),
            sessions: RefCell::default(),
            icons: Rc::new(RefCell::new(local_icons())),
            settings: web_settings(),
            downloading: RefCell::default(),
            store,
            theme,
            ledger: Ledger::default(),
            picker: Picker::default(),
        });
        hub.set_up_web_context();
        hub.set_up_actions();
        hub.set_up_window();
        let h = Rc::downgrade(&hub);
        glib::timeout_add_seconds_local(LOOK, move || {
            let Some(hub) = h.upgrade() else { return glib::ControlFlow::Break };
            hub.unload_hidden();
            glib::ControlFlow::Continue
        });

        match hub.store.accounts() {
            Some(accounts) => {
                hub.load_saved_icons(|| {});
                hub.apply(accounts);
                if !wanted.is_some_and(|id| hub.show_id(&id)) {
                    hub.show_last();
                }
            }
            None => {
                hub.bar.set_visible(false);
                let h = Rc::downgrade(&hub);
                hub.load_saved_icons(move || {
                    if let Some(hub) = h.upgrade() {
                        hub.show_setup();
                    }
                });
            }
        }
        hub
    }

    pub fn present(&self) {
        self.window.present();
    }

    fn page(&self) -> Option<Rc<Page>> {
        self.current.borrow().clone()
    }

    fn find(&self, id: &str) -> Option<Rc<Page>> {
        self.pages.borrow().iter().find(|p| p.id == id).cloned()
    }

    /// Shows an account's tab, if it has one.
    pub fn show_id(self: &Rc<Self>, id: &str) -> bool {
        self.find(id).inspect(|page| self.show(page)).is_some()
    }

    fn show_last(self: &Rc<Self>) {
        if !self.store.last_tab().is_some_and(|id| self.show_id(&id)) {
            let first = self.pages.borrow().first().cloned();
            if let Some(page) = first {
                self.show(&page);
            }
        }
    }

    /// Moves `step` tabs to the right, going round at the end.
    fn step(self: &Rc<Self>, step: isize) {
        let pages = self.pages.borrow().clone();
        let at = self.page().and_then(|now| pages.iter().position(|p| p.id == now.id));
        if let Some(at) = at {
            self.show(&pages[(at as isize + step).rem_euclid(pages.len() as isize) as usize]);
        }
    }

    fn show(self: &Rc<Self>, page: &Rc<Page>) {
        if let Some(before) = self.current.replace(Some(page.clone())) {
            before.left_at.set(Instant::now());
        }
        for p in self.pages.borrow().iter() {
            p.tab.set_active(p.id == page.id);
        }
        self.bar.set_visible(true);
        self.stack.set_visible_child_name(&page.id);
        if let Some(setup) = self.setup.take() {
            self.stack.remove(setup.widget());
        }
        if self.store.last_tab().as_deref() != Some(&page.id) {
            self.store.set_last_tab(&page.id);
        }
        self.window.set_title(Some(&format!("{} - Denden", page.label.borrow())));
        if let Some(viewport) = self.tabs.parent().and_downcast::<gtk::Viewport>() {
            viewport.scroll_to(&page.tab, None);
        }
        self.open(page);
        if page.site.local {
            self.update_ledger(page, false);
        }
        self.update_back();
        self.mark_seen();
        if let Some(view) = &*page.view.borrow() {
            view.grab_focus();
        }
    }

    // ---- Accounts --------------------------------------------------------------

    fn show_setup(self: &Rc<Self>) {
        if self.setup.borrow().is_some() {
            return;
        }
        let saved = self.store.accounts();
        let first_time = saved.is_none();
        let accounts = saved.unwrap_or_else(|| self.store.suggested_accounts());
        let icons = self.icons.clone();
        let hub = Rc::downgrade(self);
        let setup = Setup::new(
            accounts,
            self.store.next_number(),
            first_time,
            move |site| icons.borrow().get(site.id).cloned(),
            move |choice| {
                let Some(hub) = hub.upgrade() else { return };
                if let Some((accounts, next_number)) = choice {
                    hub.store.set_accounts(&accounts, next_number);
                    hub.apply(accounts);
                }
                match hub.page() {
                    Some(page) => hub.show(&page),
                    None => hub.show_last(),
                }
            },
        );
        self.stack.add_named(setup.widget(), Some("setup"));
        self.stack.set_visible_child_name("setup");
        self.window.set_title(Some("Denden"));
        setup.focus();
        self.setup.replace(Some(setup));
    }

    /// Makes the tabs match the accounts. Tabs that stay keep their page.
    fn apply(self: &Rc<Self>, accounts: Vec<Account>) {
        let mut old = self.pages.take();
        let mut pages = Vec::new();
        for account in accounts.into_iter().filter(|a| a.open) {
            let page = match old.iter().position(|p| p.id == account.id) {
                Some(i) => old.remove(i),
                None => self.add_page(&account),
            };
            page.set_label(&account.label(), pages.len());
            self.set_notify(&page, account.notify);
            pages.push(page);
        }
        for page in old {
            self.close_page(&page);
        }
        while let Some(tab) = self.tabs.first_child() {
            self.tabs.remove(&tab);
        }
        for page in &pages {
            self.tabs.append(&page.tab);
        }
        self.pages.replace(pages);

        // Accounts that may notify have to be loaded to do so. They come one at a
        // time and after the tab on screen, so opening the app does not feel slow.
        let hub = Rc::downgrade(self);
        let waited = Cell::new(0);
        glib::timeout_add_seconds_local(1, move || {
            let Some(hub) = hub.upgrade() else { return glib::ControlFlow::Break };
            let pages = hub.pages.borrow().clone();
            let waits = |p: &Page| p.notify.get() && !p.site.local && p.view.borrow().is_none();
            let Some(next) = pages.iter().find(|p| waits(p)) else {
                return glib::ControlFlow::Break;
            };
            waited.set(waited.get() + 1);
            let loading = pages.iter().any(|p| p.view.borrow().as_ref().is_some_and(|v| v.is_loading()));
            if !loading || waited.get() >= TURN {
                waited.set(0);
                hub.open(next);
            }
            glib::ControlFlow::Continue
        });
    }

    fn add_page(self: &Rc<Self>, account: &Account) -> Rc<Page> {
        let page = Rc::new(Page::new(account, self.session_for(account)));
        page.set_icon(self.icons.borrow().get(page.site.id));
        self.stack.add_named(&page.container, Some(&page.id));

        let (hub, p) = (Rc::downgrade(self), Rc::downgrade(&page));
        page.tab.connect_clicked(move |_| {
            if let (Some(hub), Some(page)) = (hub.upgrade(), p.upgrade()) {
                hub.show(&page);
            }
        });
        self.load_when_pointed_at(&page);
        let action = gio::SimpleAction::new_stateful(&format!("notify-{}", page.id), None, &false.to_variant());
        let (hub, p) = (Rc::downgrade(self), Rc::downgrade(&page));
        action.connect_activate(move |_, _| {
            if let (Some(hub), Some(page)) = (hub.upgrade(), p.upgrade()) {
                hub.store.set_notify(&page.id, !page.notify.get());
                hub.set_notify(&page, !page.notify.get());
            }
        });
        self.window.add_action(&action);

        // On and in the menu only while allowed: there to take it back. Only
        // the site's own question can allow it.
        for name in ["microphone", "camera"] {
            let action = gio::SimpleAction::new_stateful(&format!("{name}-{}", page.id), None, &false.to_variant());
            let (hub, p) = (Rc::downgrade(self), Rc::downgrade(&page));
            action.connect_activate(move |_, _| {
                if let (Some(hub), Some(page)) = (hub.upgrade(), p.upgrade()) {
                    let (mic, camera) = hub.store.media(&page.id);
                    hub.set_media(&page, (mic && name != "microphone", camera && name != "camera"));
                }
            });
            self.window.add_action(&action);
        }
        self.show_media(&page);
        page
    }

    /// Starts loading a tab a moment before the click that opens it.
    fn load_when_pointed_at(self: &Rc<Self>, page: &Rc<Page>) {
        if page.site.local {
            return;
        }
        let pointer = gtk::EventControllerMotion::new();
        let (hub, p) = (Rc::downgrade(self), Rc::downgrade(page));
        pointer.connect_enter(move |pointer, _, _| {
            let (hub, p, pointer) = (hub.clone(), p.clone(), pointer.downgrade());
            glib::timeout_add_local_once(REST, move || {
                if let (Some(hub), Some(page), Some(pointer)) = (hub.upgrade(), p.upgrade(), pointer.upgrade())
                    && pointer.contains_pointer()
                {
                    hub.open(&page);
                }
            });
        });
        page.tab.add_controller(pointer);
    }

    fn close_page(&self, page: &Rc<Page>) {
        if self.page().is_some_and(|p| p.id == page.id) {
            self.current.take();
        }
        for name in ["notify", "microphone", "camera"] {
            self.window.remove_action(&format!("{name}-{}", page.id));
        }
        self.app.withdraw_notification(&page.id);
        page.menu.unparent();
        self.stack.remove(&page.container);
        page.drop_view();
    }

    /// Whether unloading the tab would go unnoticed, as far as the app can tell.
    fn is_idle(&self, page: &Page) -> bool {
        let Some(view) = &*page.view.borrow() else { return false };
        let off = webkit::MediaCaptureState::None;
        page.left_at.get().elapsed() >= KEEP
            && self.page().is_none_or(|p| p.id != page.id)
            && !page.notify.get()
            && !view.is_playing_audio()
            && view.microphone_capture_state() == off
            && view.camera_capture_state() == off
            && page.asks.first_child().is_none()
            && !page.popup.upgrade().is_some_and(|w| w.is_visible())
            && self.downloading.borrow().is_empty()
    }

    /// Unloads tabs that were out of view for long. Hidden pages keep all their
    /// memory, often over 1 GB each, and WebKit does not take it back.
    fn unload_hidden(self: &Rc<Self>) {
        for page in self.pages.borrow().iter().filter(|p| self.is_idle(p)) {
            let Some(view) = page.view.borrow().clone() else { continue };
            let (hub, p) = (Rc::downgrade(self), Rc::downgrade(page));
            let world = Some("denden-draft");
            view.evaluate_javascript(include_str!("draft.js"), world, None, gio::Cancellable::NONE, move |typed| {
                // The tab may have been opened while the page was answering.
                if let (Some(hub), Some(page)) = (hub.upgrade(), p.upgrade())
                    && typed.is_ok_and(|typed| !typed.to_boolean())
                    && hub.is_idle(&page)
                {
                    page.unload();
                }
            });
        }
    }

    fn session_for(self: &Rc<Self>, account: &Account) -> webkit::NetworkSession {
        let key = if account.is_extra() { account.id.as_str() } else { "" };
        if let Some(session) = self.sessions.borrow().get(key) {
            return session.clone();
        }
        let session = open_session(key);
        let hub = Rc::downgrade(self);
        session.connect_download_started(move |_, download| {
            if let Some(hub) = hub.upgrade() {
                hub.download(download);
            }
        });
        self.sessions.borrow_mut().insert(key.into(), session.clone());
        session
    }

    /// Creates the web view when a tab is needed and not loaded.
    fn open(self: &Rc<Self>, page: &Rc<Page>) {
        if page.view.borrow().is_some() || (page.site.local && !ledger::page().exists()) {
            return;
        }
        let scripts = readable_icons();
        let hub = Rc::downgrade(self);
        files::allow_paste(&scripts, move |why| {
            if let Some(hub) = hub.upgrade() {
                hub.show_toast(why, None);
            }
        });
        let view = webkit::WebView::builder()
            .network_session(&page.session)
            .settings(&self.settings)
            .user_content_manager(&scripts)
            .zoom_level(self.store.zoom(&page.id))
            .vexpand(true)
            .hexpand(true)
            .build();
        // Clips the website to the pane's rounded corners.
        view.add_css_class("site");
        view.set_overflow(gtk::Overflow::Hidden);
        view.set_background_color(&self.theme.page_background());
        self.wire(page, &view, None);
        self.wire_tab(page, &view);
        page.body.add_named(&view, Some("web"));
        page.body.set_visible_child_name("web");
        let last = page.state.take().and_then(|state| {
            view.restore_session_state(&state);
            view.back_forward_list()?.current_item()
        });
        match last {
            Some(last) => view.go_to_back_forward_list_item(&last),
            None => view.load_uri(&self.for_user(page, page.site.home)),
        }
        page.left_at.set(Instant::now());
        page.view.replace(Some(view));
    }

    // ---- Window, actions, keys ------------------------------------------------

    fn set_up_window(self: &Rc<Self>) {
        let hub = Rc::downgrade(self);
        self.toast_open.connect_clicked(move |_| {
            let Some(hub) = hub.upgrade() else { return };
            if let Some(path) = hub.toast_file.take() {
                gtk::FileLauncher::new(Some(&gio::File::for_path(path)))
                    .launch(Some(&hub.window), gio::Cancellable::NONE, |r| {
                        if let Err(e) = r {
                            eprintln!("denden: could not open file: {e}");
                        }
                    });
            }
            hub.toast.set_reveal_child(false);
            hub.toast.set_visible(false);
        });

        let hub = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |_| {
            let Some(hub) = hub.upgrade() else { return };
            hub.mark_seen();
            if let Some(page) = hub.page().filter(|p| p.site.local && hub.is_watching(p)) {
                hub.update_ledger(&page, false);
            }
        });

        let hub = Rc::downgrade(self);
        self.theme.on_change(move || {
            let Some(hub) = hub.upgrade() else { return };
            hub.theme.apply();
            for page in hub.pages.borrow().iter() {
                if let Some(view) = &*page.view.borrow() {
                    view.set_background_color(&hub.theme.page_background());
                }
            }
        });

        let hub = Rc::downgrade(self);
        self.window.connect_close_request(move |w| {
            if let Some(hub) = hub.upgrade() {
                if !w.is_maximized() && !w.is_fullscreen() {
                    hub.store.set_window_size(w.default_size());
                }
                hub.store.finish();
                hub.app.quit();
            }
            glib::Propagation::Proceed
        });
    }

    fn action(self: &Rc<Self>, name: &str, keys: &[&str], run: impl Fn(&Rc<Self>) + 'static) {
        let action = gio::SimpleAction::new(name, None);
        let hub = Rc::downgrade(self);
        action.connect_activate(move |_, _| {
            if let Some(hub) = hub.upgrade() {
                run(&hub);
            }
        });
        self.window.add_action(&action);
        self.app.set_accels_for_action(&format!("win.{name}"), keys);
    }

    /// An action whose parameter is an account id.
    fn page_action(
        self: &Rc<Self>,
        map: &impl IsA<gio::ActionMap>,
        name: &str,
        run: impl Fn(&Rc<Self>, &Rc<Page>) + 'static,
    ) {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let hub = Rc::downgrade(self);
        action.connect_activate(move |_, id| {
            let Some(hub) = hub.upgrade() else { return };
            if let Some(page) = id.and_then(|v| v.str()).and_then(|id| hub.find(id)) {
                run(&hub, &page);
            }
        });
        map.add_action(&action);
    }

    fn set_up_actions(self: &Rc<Self>) {
        self.action("quit", &["<Ctrl>q"], |h| h.window.close());
        self.action("reload", &["<Ctrl>r", "F5"], |h| {
            if let Some(page) = h.page() {
                h.reload(&page);
            }
        });
        self.action("back", &["<Alt>Left"], |h| {
            if let Some(page) = h.page()
                && let Some(view) = &*page.view.borrow()
            {
                view.go_back();
            }
        });
        self.action("next", &["<Ctrl>Page_Down"], |h| h.step(1));
        self.action("previous", &["<Ctrl>Page_Up"], |h| h.step(-1));
        self.action("accounts", &[], |h| h.show_setup());
        // GTK uses Ctrl+Tab to move focus, so take it before anything else can.
        let tabs = gtk::ShortcutController::new();
        tabs.set_propagation_phase(gtk::PropagationPhase::Capture);
        for (keys, action) in [
            ("<Ctrl>Tab", "win.next"),
            ("<Ctrl><Shift>Tab|<Ctrl><Shift>ISO_Left_Tab", "win.previous"),
        ] {
            tabs.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(keys),
                Some(gtk::NamedAction::new(action)),
            ));
        }
        self.window.add_controller(tabs);
        self.action("zoom-in", &["<Ctrl>plus", "<Ctrl>equal", "<Ctrl>KP_Add"], |h| h.zoom(|z| z + 0.1));
        self.action("zoom-out", &["<Ctrl>minus", "<Ctrl>KP_Subtract"], |h| h.zoom(|z| z - 0.1));
        self.action("zoom-reset", &["<Ctrl>0", "<Ctrl>KP_0"], |h| h.zoom(|_| 1.0));

        self.page_action(&self.window, "reload-tab", |h, page| h.reload(page));
        self.page_action(&self.window, "home-tab", |h, page| {
            h.show(page);
            h.load(page, &h.for_user(page, page.site.home));
        });
        // Clicked desktop notifications arrive on the application.
        self.page_action(&self.app, "open-tab", |h, page| {
            h.show(page);
            h.present();
        });

        let nth = gio::SimpleAction::new("tab", Some(glib::VariantTy::INT32));
        let hub = Rc::downgrade(self);
        nth.connect_activate(move |_, n| {
            let (Some(hub), Some(n)) = (hub.upgrade(), n.and_then(|n| n.get::<i32>())) else { return };
            let page = hub.pages.borrow().get(n as usize - 1).cloned();
            if let Some(page) = page {
                hub.show(&page);
            }
        });
        self.window.add_action(&nth);
        for n in 1..=9 {
            self.app.set_accels_for_action(&format!("win.tab({n})"), &[&format!("<Ctrl>{n}")]);
        }
    }

    fn zoom(&self, change: impl Fn(f64) -> f64) {
        let Some(page) = self.page() else { return };
        if let Some(view) = &*page.view.borrow() {
            let level = (change(view.zoom_level()) * 10.0).round().clamp(5.0, 30.0) / 10.0;
            view.set_zoom_level(level);
            self.store.set_zoom(&page.id, level);
        }
    }

    fn reload(self: &Rc<Self>, page: &Rc<Page>) {
        let was_loaded = page.view.borrow().is_some();
        self.open(page);
        if page.site.local {
            return self.update_ledger(page, true);
        }
        if !was_loaded {
            return;
        }
        if let Some(url) = page.failed_url.take() {
            self.load(page, &url);
        } else if let Some(view) = &*page.view.borrow() {
            page.body.set_visible_child_name("web");
            view.reload();
        }
    }

    /// Builds the ledger again when it is old or `now` is set. The tab keeps
    /// showing the last one, with a spinner, until the new one is ready.
    fn update_ledger(self: &Rc<Self>, page: &Rc<Page>, now: bool) {
        if self.ledger.is_building() || !(now || self.ledger.is_due()) {
            return;
        }
        page.set_busy(true);
        if page.view.borrow().is_none() {
            page.set_status("Building the Token Ledger", "The first time takes about a minute.");
            page.retry.set_visible(false);
        }
        let hub = self.clone();
        glib::spawn_future_local(async move {
            let result = hub.ledger.build().await;
            // The tab may have been closed or replaced in the meantime.
            let Some(page) = hub.pages.borrow().iter().find(|p| p.site.local).cloned() else { return };
            page.set_busy(false);
            page.retry.set_visible(true);
            match result {
                Ok(()) if page.view.borrow().is_some() => {
                    if let Some(view) = &*page.view.borrow() {
                        page.body.set_visible_child_name("web");
                        view.reload();
                    }
                }
                Ok(()) => hub.open(&page),
                Err(e) if page.view.borrow().is_some() => {
                    hub.show_toast(&format!("The Token Ledger was not updated: {e}"), None);
                }
                Err(e) => page.set_status("The Token Ledger could not be built", &e),
            }
        });
    }

    /// Gemini's plain address opens Google's first account. This one opens the
    /// account the tab used last.
    fn for_user(&self, page: &Page, url: &str) -> String {
        sites::for_google_user(url, self.store.google_user(&page.id))
    }

    fn load(&self, page: &Page, url: &str) {
        if let Some(view) = &*page.view.borrow() {
            page.body.set_visible_child_name("web");
            view.load_uri(url);
        }
    }

    fn update_back(&self) {
        let can = self.page().is_some_and(|p| p.view.borrow().as_ref().is_some_and(|v| v.can_go_back()));
        if let Some(action) = self.window.lookup_action("back").and_downcast::<gio::SimpleAction>() {
            action.set_enabled(can);
        }
        self.back.set_sensitive(can);
    }

    // ---- Links ---------------------------------------------------------------

    /// Opens a URL wherever `classify` says it belongs, when that is not `view` itself.
    fn send_away(self: &Rc<Self>, dest: Dest, url: &str) {
        match dest {
            Dest::Tab(i) => {
                let page = self.pages.borrow().iter().find(|p| p.site.id == SITES[i].id).cloned();
                match page {
                    Some(page) => {
                        self.show(&page);
                        self.load(&page, &self.for_user(&page, url));
                    }
                    // The user has not opened that app here.
                    None => self.send_away(Dest::Browser, url),
                }
            }
            Dest::Browser => {
                let context = WidgetExt::display(&self.window).app_launch_context();
                gio::AppInfo::launch_default_for_uri_async(
                    url, Some(&context), gio::Cancellable::NONE, |r| {
                        if let Err(e) = r {
                            eprintln!("denden: could not open the browser: {e}");
                        }
                    });
            }
            Dest::Blocked => eprintln!("denden: blocked a link this app cannot open"),
            Dest::Here | Dest::Login => {}
        }
    }

    fn decide(
        self: &Rc<Self>,
        page: &Rc<Page>,
        view: &webkit::WebView,
        popup: Option<&gtk::Window>,
        decision: &webkit::PolicyDecision,
        kind: webkit::PolicyDecisionType,
    ) -> bool {
        use webkit::{NavigationType::LinkClicked, PolicyDecisionType as Kind};
        let stays = |dest| matches!(dest, Dest::Here | Dest::Login);

        if let Some(response) = decision.downcast_ref::<webkit::ResponsePolicyDecision>() {
            let url = response.request().and_then(|r| r.uri()).unwrap_or_default();
            let main = response.is_main_frame_main_resource();
            let dest = sites::classify(page.site, &url);
            // Redirects and scripts can lead outside without a click. This is
            // the one place that knows whether it is the page or just a frame.
            if main && !stays(dest) {
                decision.ignore();
                self.send_away(dest, &url);
                if let Some(window) = popup {
                    window.close();
                }
                return true;
            }
            if !response.is_mime_type_supported() {
                decision.download();
                return true;
            }
            return false;
        }

        let Some(action) = decision
            .downcast_ref::<webkit::NavigationPolicyDecision>()
            .and_then(|d| d.navigation_action())
        else {
            return false;
        };
        let url = action.request().and_then(|r| r.uri()).unwrap_or_default();
        let clicked = action.navigation_type() == LinkClicked;
        let dest = sites::classify(page.site, &url);
        match kind {
            Kind::NewWindowAction if !stays(dest) => {
                decision.ignore();
                // Only what the user did may open other apps or tabs.
                if clicked || action.is_user_gesture() {
                    self.send_away(dest, &url);
                }
                true
            }
            // A plain "open in new tab" link to the same site: there is one tab per site.
            Kind::NewWindowAction if clicked && dest == Dest::Here && url.starts_with("http") => {
                decision.ignore();
                view.load_uri(&url);
                true
            }
            Kind::NavigationAction if clicked && !stays(dest) => {
                decision.ignore();
                self.send_away(dest, &url);
                true
            }
            _ => false,
        }
    }

    /// Handlers shared by tabs and login popups.
    fn wire(self: &Rc<Self>, page: &Rc<Page>, view: &webkit::WebView, popup: Option<&gtk::Window>) {
        let (hub, p) = (Rc::downgrade(self), page.clone());
        let window = popup.map(|w| w.downgrade());
        view.connect_decide_policy(move |view, decision, kind| {
            let window = window.as_ref().and_then(|w| w.upgrade());
            hub.upgrade().is_some_and(|h| h.decide(&p, view, window.as_ref(), decision, kind))
        });

        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_create(move |parent, _| {
            hub.upgrade().map(|h| h.open_popup(&p, parent).upcast())
        });

        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_permission_request(move |_, request| {
            hub.upgrade().is_some_and(|h| h.permission(&p, request))
        });

        let hub = Rc::downgrade(self);
        view.connect_run_file_chooser(move |view, request| {
            let Some(hub) = hub.upgrade() else { return false };
            hub.picker.run(view.root().and_downcast_ref::<gtk::Window>(), request)
        });

        // Sites look this up first, and show their own request when it is not granted.
        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_query_permission_state(move |_, query| {
            let Some(hub) = hub.upgrade() else { return false };
            let (mic, camera) = hub.store.media(&p.id);
            let granted = match query.name().as_deref() {
                Some("microphone") => mic,
                Some("camera") => camera,
                _ => false,
            };
            if granted {
                query.finish(webkit::PermissionState::Granted);
            }
            granted
        });
    }

    /// Sites open their login providers in a small window that must be able to
    /// talk back to the page, so it cannot be sent to another browser.
    fn open_popup(self: &Rc<Self>, page: &Rc<Page>, parent: &webkit::WebView) -> webkit::WebView {
        let view = webkit::WebView::builder().related_view(parent).settings(&self.settings).build();
        let window = gtk::Window::builder()
            .transient_for(&self.window)
            .destroy_with_parent(true)
            .title(page.site.name)
            .default_width(520)
            .default_height(680)
            .css_classes(["hub"])
            .child(&view)
            .build();
        page.popup.set(Some(&window));
        let keys = gtk::ShortcutController::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Ctrl>w"),
            Some(gtk::NamedAction::new("window.close")),
        ));
        window.add_controller(keys);
        self.wire(page, &view, Some(&window));
        view.bind_property("title", &window, "title")
            .transform_to(|_, title: Option<String>| title.filter(|t| !t.is_empty()))
            .build();
        let w = window.downgrade();
        view.connect_ready_to_show(move |_| {
            if let Some(w) = w.upgrade() {
                w.present();
            }
        });
        let w = window.downgrade();
        view.connect_close(move |_| {
            if let Some(w) = w.upgrade() {
                w.close();
            }
        });
        view
    }

    // ---- One tab -------------------------------------------------------------

    fn wire_tab(self: &Rc<Self>, page: &Rc<Page>, view: &webkit::WebView) {
        let (p, icons) = (page.clone(), self.icons.clone());
        view.connect_favicon_notify(move |v| {
            if let Some(icon) = v.favicon().filter(|_| !p.site.local) {
                p.set_icon(Some(&icon));
                icons.borrow_mut().insert(p.site.id, icon);
            }
        });

        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_is_loading_notify(move |v| {
            let building = p.site.local && hub.upgrade().is_some_and(|h| h.ledger.is_building());
            p.set_busy(v.is_loading() || building);
        });

        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_title_notify(move |_| {
            if let Some(hub) = hub.upgrade() {
                hub.title_changed(&p);
            }
        });

        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_uri_notify(move |v| {
            if let Some(hub) = hub.upgrade() {
                hub.update_back();
                if let Some(user) = v.uri().and_then(|url| sites::google_user(&url))
                    && user != hub.store.google_user(&p.id)
                {
                    hub.store.set_google_user(&p.id, user);
                }
            }
        });

        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_load_changed(move |_, event| {
            if event == webkit::LoadEvent::Finished {
                p.loaded_at.set(Some(Instant::now()));
            }
            if let Some(hub) = hub.upgrade() {
                hub.update_back();
            }
        });

        let p = page.clone();
        view.connect_load_failed(move |_, _, url, error| {
            let expected = error.matches(webkit::NetworkError::Cancelled)
                || error.matches(webkit::PolicyError::FrameLoadInterruptedByPolicyChange);
            if !expected {
                p.failed_url.replace(Some(url.into()));
                p.set_status(&format!("{} did not load", p.label.borrow()), error.message());
            }
            true
        });

        let p = page.clone();
        view.connect_web_process_terminated(move |_, reason| {
            let why = match reason {
                webkit::WebProcessTerminationReason::TerminatedByApi => return,
                webkit::WebProcessTerminationReason::ExceededMemoryLimit => "The page used too much memory.",
                _ => "The page stopped unexpectedly.",
            };
            p.set_status(&format!("{} closed", p.label.borrow()), why);
        });

        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_show_notification(move |_, note| {
            if let Some(hub) = hub.upgrade() {
                hub.site_notification(&p, note);
            }
            true
        });

        // Full-screen video: WebKit resizes the window, the bar is ours to hide.
        let bar = self.bar.clone();
        view.connect_enter_fullscreen(move |_| {
            bar.set_visible(false);
            false
        });
        let bar = self.bar.clone();
        view.connect_leave_fullscreen(move |_| {
            bar.set_visible(true);
            false
        });
    }

    // ---- Unread counts and notifications --------------------------------------

    fn is_watching(&self, page: &Page) -> bool {
        self.window.is_active()
            && self.setup.borrow().is_none()
            && self.current.borrow().as_ref().is_some_and(|p| p.id == page.id)
    }

    fn mark_seen(&self) {
        let Some(page) = self.page() else { return };
        if self.is_watching(&page) {
            page.announced.set(page.count.get());
            page.notes.borrow_mut().clear();
            self.app.withdraw_notification(&page.id);
        }
    }

    fn title_changed(self: &Rc<Self>, page: &Rc<Page>) {
        let now = page.title_count();
        if now >= page.count.get() {
            let rose = now > page.count.get();
            page.set_count(now);
            if rose {
                self.count_rose(page);
            }
            return;
        }
        let (hub, page) = (Rc::downgrade(self), page.clone());
        glib::timeout_add_local_once(BLINK, move || {
            let now = page.title_count();
            if now < page.count.get() {
                page.set_count(now);
                page.announced.set(page.announced.get().min(now));
                if let Some(hub) = hub.upgrade() {
                    hub.mark_seen();
                }
            }
        });
    }

    /// Instagram, LinkedIn and X deliver notifications through browser push,
    /// which WebKitGTK does not have. Their unread count is what we can go by.
    fn count_rose(self: &Rc<Self>, page: &Rc<Page>) {
        let count = page.count.get();
        let settled = page.loaded_at.get().is_some_and(|t| t.elapsed() > SETTLE);
        if !settled || self.is_watching(page) {
            page.announced.set(page.announced.get().max(count));
            return;
        }
        if count <= page.announced.get() {
            return;
        }
        page.announced.set(count);
        // Give the site a moment to send its own, more detailed notification.
        let (hub, page) = (Rc::downgrade(self), page.clone());
        glib::timeout_add_local_once(Duration::from_secs(2), move || {
            let Some(hub) = hub.upgrade() else { return };
            let site_did = page.last_site_note.get().is_some_and(|t| t.elapsed() < Duration::from_secs(6));
            if !site_did && !hub.is_watching(&page) {
                hub.notify(&page, &page.label.borrow(), &format!("{count} unread"));
            }
        });
    }

    fn site_notification(&self, page: &Page, note: &webkit::Notification) {
        page.last_site_note.set(Some(Instant::now()));
        if self.is_watching(page) {
            return;
        }
        let label = page.label.borrow();
        // With several accounts of one app, say which one it is.
        let several = self.pages.borrow().iter().filter(|p| p.site.id == page.site.id).count() > 1;
        let title = match note.title().filter(|t| !t.is_empty()) {
            Some(title) if several => format!("{title} - {label}"),
            Some(title) => title.into(),
            None => label.clone(),
        };
        self.notify(
            page,
            &title,
            note.body().as_deref().unwrap_or_default(),
        );
        page.notes.replace(vec![note.clone()]);
    }

    /// One notification per account at a time: a newer one replaces the older.
    fn notify(&self, page: &Page, title: &str, body: &str) {
        if !page.notify.get() {
            return;
        }
        let note = gio::Notification::new(title);
        note.set_body(Some(body));
        note.set_icon(&gio::ThemedIcon::new(crate::APP_ID));
        note.set_default_action_and_target_value("app.open-tab", Some(&page.id.to_variant()));
        self.app.send_notification(Some(&page.id), &note);
    }

    fn set_notify(&self, page: &Page, on: bool) {
        page.notify.set(on);
        let action = self.window.lookup_action(&format!("notify-{}", page.id));
        if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
            action.set_state(&on.to_variant());
        }
        if !on {
            self.app.withdraw_notification(&page.id);
        }
    }

    // ---- Permissions -----------------------------------------------------------

    fn permission(self: &Rc<Self>, page: &Rc<Page>, request: &webkit::PermissionRequest) -> bool {
        if request.is::<webkit::NotificationPermissionRequest>() {
            // The site may always send; `notify` drops what the user switched
            // off. That way the switch works at once, without a reload.
            request.allow();
        } else if let Some(media) = request.downcast_ref::<webkit::UserMediaPermissionRequest>() {
            let (mic, camera) = (media.is_for_audio_device(), media.is_for_video_device());
            let (mic_ok, camera_ok) = self.store.media(&page.id);
            if !mic && !camera {
                request.deny(); // screen sharing
            } else if (!mic || mic_ok) && (!camera || camera_ok) {
                request.allow();
            } else {
                let what = match (mic, camera) {
                    (true, true) => "microphone and camera",
                    (true, false) => "microphone",
                    _ => "camera",
                };
                let (hub, p, request) = (Rc::downgrade(self), page.clone(), request.clone());
                page.ask(
                    &format!("Let {} always use your {what}? To undo it, right-click the tab.", page.label.borrow()),
                    ("Don't allow", "Allow"),
                    true,
                    move |yes| {
                        if yes {
                            if let Some(hub) = hub.upgrade() {
                                // Another question may have been answered since.
                                let (mic_ok, camera_ok) = hub.store.media(&p.id);
                                hub.set_media(&p, (mic_ok || mic, camera_ok || camera));
                            }
                            request.allow();
                        } else {
                            request.deny();
                        }
                    },
                );
            }
        } else {
            request.deny();
        }
        true
    }

    fn set_media(&self, page: &Page, allowed: (bool, bool)) {
        self.store.set_media(&page.id, allowed);
        self.show_media(page);
        // Taking it back also stops a recording that is running.
        if let Some(view) = &*page.view.borrow() {
            if !allowed.0 {
                view.set_microphone_capture_state(webkit::MediaCaptureState::None);
            }
            if !allowed.1 {
                view.set_camera_capture_state(webkit::MediaCaptureState::None);
            }
        }
    }

    fn show_media(&self, page: &Page) {
        let (mic, camera) = self.store.media(&page.id);
        for (name, on) in [("microphone", mic), ("camera", camera)] {
            let action = self.window.lookup_action(&format!("{name}-{}", page.id));
            if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
                action.set_state(&on.to_variant());
                action.set_enabled(on);
            }
        }
    }

    // ---- Session: icons, permissions known at start, downloads --------------------

    fn set_up_web_context(self: &Rc<Self>) {
        if let Some(context) = webkit::WebContext::default() {
            context.set_spell_checking_enabled(true);
            self.serve_ledger(&context);
            // Sites may always send. Whether anything is shown is the user's
            // choice on the start screen, and `notify` applies it.
            context.connect_initialize_notification_permissions(|context| {
                let origins: Vec<_> = SITES.iter().filter(|s| !s.local).map(|s| webkit::SecurityOrigin::for_uri(s.home)).collect();
                context.initialize_notification_permissions(&origins.iter().collect::<Vec<_>>(), &[]);
            });
        }
    }

    /// Serves the ledger's address from its file, and only to its own tab.
    fn serve_ledger(self: &Rc<Self>, context: &webkit::WebContext) {
        let hub = Rc::downgrade(self);
        context.register_uri_scheme(sites::LEDGER_SCHEME, move |request| {
            let own_tab = hub.upgrade().is_some_and(|hub| {
                hub.pages.borrow().iter().any(|p| p.site.local && *p.view.borrow() == request.web_view())
            });
            let file = if own_tab {
                gio::File::for_path(ledger::page()).read(gio::Cancellable::NONE)
            } else {
                Err(glib::Error::new(gio::IOErrorEnum::PermissionDenied, "Only for the Token Ledger tab"))
            };
            match file {
                Ok(file) => {
                    // The page does not name its encoding; without it "–" is garbled.
                    let response = webkit::URISchemeResponse::new(&file, -1);
                    response.set_content_type("text/html; charset=utf-8");
                    request.finish_with_response(&response);
                }
                Err(mut e) => request.finish_error(&mut e),
            }
        });
    }

    /// Icons saved by earlier runs, for tabs that are not loaded yet.
    fn load_saved_icons(self: &Rc<Self>, then: impl FnOnce() + 'static) {
        let session = self.session_for(&Account::first(&SITES[0]));
        let Some(saved) = session.website_data_manager().and_then(|m| m.favicon_database()) else {
            return then();
        };
        let then = Rc::new(RefCell::new(Some(then)));
        let left = Rc::new(Cell::new(SITES.len()));
        for site in SITES {
            let (hub, then, left) = (Rc::downgrade(self), then.clone(), left.clone());
            saved.favicon(site.home, gio::Cancellable::NONE, move |icon| {
                if let (Ok(icon), Some(hub)) = (icon, hub.upgrade()) {
                    for page in hub.pages.borrow().iter().filter(|p| p.site.id == site.id) {
                        page.set_icon(Some(&icon));
                    }
                    hub.icons.borrow_mut().insert(site.id, icon);
                }
                left.set(left.get() - 1);
                if left.get() == 0
                    && let Some(then) = then.take()
                {
                    then();
                }
            });
        }
    }

    fn download(self: &Rc<Self>, download: &webkit::Download) {
        let hub = Rc::downgrade(self);
        download.connect_decide_destination(move |download, suggested| {
            let Some(hub) = hub.upgrade() else { return false };
            let folder = glib::user_special_dir(glib::UserDirectory::Downloads)
                .unwrap_or_else(|| glib::home_dir().join("Downloads"));
            if let Err(e) = std::fs::create_dir_all(&folder) {
                eprintln!("denden: {}: {e}", folder.display());
            }
            // Two downloads can start before either file exists on disk.
            let mut busy = hub.downloading.borrow_mut();
            let name = sites::free_name(&sites::safe_name(suggested), |n| {
                let path = folder.join(n);
                path.exists() || busy.contains(&path)
            });
            let path = folder.join(name);
            download.set_destination(&path.to_string_lossy());
            busy.insert(path);
            true
        });

        // "finished" also follows "failed", so remember which one it was.
        let failed = Rc::new(Cell::new(false));
        let (hub, f) = (Rc::downgrade(self), failed.clone());
        download.connect_failed(move |_, error| {
            f.set(true);
            if let Some(hub) = hub.upgrade() {
                hub.show_toast(&format!("Download failed: {}", error.message()), None);
            }
        });
        let hub = Rc::downgrade(self);
        download.connect_finished(move |download| {
            let (Some(hub), Some(path)) = (hub.upgrade(), download.destination()) else { return };
            let path = PathBuf::from(path.as_str());
            hub.downloading.borrow_mut().remove(&path);
            if !failed.get() {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                hub.show_toast(&format!("Saved {name} to Downloads"), Some(&path));
            }
        });
    }

    fn show_toast(self: &Rc<Self>, text: &str, file: Option<&Path>) {
        self.toast_text.set_text(text);
        self.toast_open.set_visible(file.is_some());
        self.toast_file.replace(file.map(Path::to_path_buf));
        self.toast.set_visible(true);
        self.toast.set_reveal_child(true);
        let turn = self.toast_turn.get().wrapping_add(1);
        self.toast_turn.set(turn);
        let hub = Rc::downgrade(self);
        glib::timeout_add_seconds_local_once(8, move || {
            if let Some(hub) = hub.upgrade().filter(|h| h.toast_turn.get() == turn) {
                hub.toast.set_reveal_child(false);
                hub.toast.set_visible(false);
            }
        });
    }
}

impl Page {
    fn new(account: &Account, session: webkit::NetworkSession) -> Self {
        let site = account.site;
        let letter = gtk::Label::builder()
            .label(&site.name[..1])
            .css_classes(["letter"])
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        let favicon = gtk::Image::builder().pixel_size(16).build();
        let icon = gtk::Stack::builder().valign(gtk::Align::Center).build();
        icon.add_named(&letter, Some("letter"));
        icon.add_named(&favicon, Some("favicon"));
        icon.add_named(&gtk::Spinner::new(), Some("busy"));

        let badge = gtk::Label::builder()
            .css_classes(["badge"])
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        let content = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
        content.append(&icon);
        let tab_label = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .width_chars(1)
            .max_width_chars(24)
            .build();
        content.append(&tab_label);
        content.append(&badge);
        let tab = gtk::ToggleButton::builder()
            .child(&content)
            .width_request(96) // names stay readable; tabs that do not fit scroll
            .focus_on_click(false)
            .build();

        let first = gio::Menu::new();
        if !site.local {
            first.append(Some("Notifications"), Some(&format!("win.notify-{}", account.id)));
            for (label, name) in [("Microphone", "microphone"), ("Camera", "camera")] {
                let item = gio::MenuItem::new(Some(label), Some(&format!("win.{name}-{}", account.id)));
                item.set_attribute_value("hidden-when", Some(&"action-disabled".to_variant()));
                first.append_item(&item);
            }
        }
        let rest = gio::Menu::new();
        for (label, action) in [("Reload", "reload-tab"), ("Home page", "home-tab")] {
            rest.append(Some(label), Some(&format!("win.{action}::{}", account.id)));
        }
        rest.append(Some("Rename and accounts…"), Some("win.accounts"));
        first.append_section(None, &rest);
        let menu = gtk::PopoverMenu::from_model(Some(&first));
        menu.set_parent(&tab);
        menu.set_has_arrow(false);
        let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let m = menu.downgrade();
        click.connect_pressed(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            if let Some(menu) = m.upgrade() {
                menu.popup();
            }
        });
        tab.add_controller(click);

        let status_title = gtk::Label::builder().css_classes(["title"]).build();
        let status_text = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).build();
        let retry = gtk::Button::builder()
            .label("Try again")
            .halign(gtk::Align::Center)
            .action_name("win.reload")
            .build();
        let status = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["status"])
            .build();
        status.append(&status_title);
        status.append(&status_text);
        status.append(&retry);
        let body = gtk::Stack::builder().vexpand(true).build();
        body.add_named(&status, Some("status"));

        let asks = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.append(&asks);
        container.append(&body);

        Self {
            id: account.id.clone(),
            site,
            label: RefCell::default(),
            notify: Cell::default(),
            session,
            tab,
            tab_label,
            menu,
            container,
            icon,
            favicon,
            badge,
            asks,
            body,
            status_title,
            status_text,
            retry,
            view: RefCell::default(),
            state: RefCell::default(),
            left_at: Cell::new(Instant::now()),
            popup: glib::WeakRef::new(),
            loaded_at: Cell::default(),
            failed_url: RefCell::default(),
            count: Cell::default(),
            announced: Cell::default(),
            last_site_note: Cell::default(),
            notes: RefCell::default(),
        }
    }

    fn set_label(&self, label: &str, position: usize) {
        self.label.replace(label.into());
        self.tab_label.set_text(label);
        self.tab.set_tooltip_text(Some(&match position {
            0..9 => format!("{label} (Ctrl+{})", position + 1),
            _ => label.into(),
        }));
    }

    fn set_icon(&self, icon: Option<&gdk::Texture>) {
        if let Some(icon) = icon {
            self.favicon.set_paintable(Some(icon));
            if self.icon.visible_child_name().as_deref() != Some("busy") {
                self.icon.set_visible_child_name("favicon");
            }
        }
    }

    fn set_busy(&self, busy: bool) {
        if let Some(spinner) = self.icon.child_by_name("busy").and_downcast::<gtk::Spinner>() {
            spinner.set_spinning(busy);
        }
        self.icon.set_visible_child_name(match (busy, self.favicon.paintable()) {
            (true, _) => "busy",
            (false, Some(_)) => "favicon",
            (false, None) => "letter",
        });
    }

    fn set_status(&self, title: &str, text: &str) {
        self.status_title.set_text(title);
        self.status_text.set_text(text);
        self.body.set_visible_child_name("status");
    }

    /// Ends the page but keeps the tab. `Hub::open` brings it back.
    fn unload(&self) {
        self.state.replace(self.view.borrow().as_ref().and_then(|v| v.session_state()));
        self.loaded_at.set(None);
        self.failed_url.take();
        self.drop_view();
        self.set_busy(false);
    }

    /// The view's handlers hold the page, so this is what lets both go.
    fn drop_view(&self) {
        if let Some(view) = self.view.take() {
            // Otherwise WebKit keeps the process, with all its memory, for a later page.
            view.terminate_web_process();
            self.body.remove(&view);
        }
    }

    fn title_count(&self) -> u32 {
        let title = self.view.borrow().as_ref().and_then(|v| v.title());
        sites::unread(title.as_deref().unwrap_or_default())
    }

    fn set_count(&self, count: u32) {
        self.count.set(count);
        self.badge.set_visible(count > 0);
        self.badge.set_text(&if count >= 99 { "99+".into() } else { count.to_string() });
    }

    /// A question above the page. It waits; it never covers the site.
    fn ask(&self, question: &str, (no, yes): (&str, &str), suggest_yes: bool, answer: impl FnOnce(bool) + 'static) {
        let row = gtk::Box::builder().spacing(8).css_classes(["ask"]).build();
        row.append(&gtk::Label::builder().label(question).wrap(true).xalign(0.0).hexpand(true).build());
        let answer = Rc::new(RefCell::new(Some(answer)));
        for (label, value) in [(no, false), (yes, true)] {
            let button = gtk::Button::builder().label(label).valign(gtk::Align::Center).build();
            if value == suggest_yes {
                button.add_css_class("suggested");
            }
            let (asks, r, answer) = (self.asks.clone(), row.downgrade(), answer.clone());
            button.connect_clicked(move |_| {
                if let Some(row) = r.upgrade() {
                    asks.remove(&row);
                }
                if let Some(answer) = answer.take() {
                    answer(value);
                }
            });
            row.append(&button);
        }
        self.asks.append(&row);
    }
}

/// A profile kept between runs: the shared one for "", else the account's own.
fn open_session(account: &str) -> webkit::NetworkSession {
    let (data, cache) = profile_folders(account);
    make_private(&glib::user_data_dir().join("denden"));
    make_private(&data);
    let session = webkit::NetworkSession::new(data.to_str(), cache.to_str());
    if let (Some(cookies), Some(file)) = (session.cookie_manager(), data.join("cookies.sqlite").to_str()) {
        cookies.set_persistent_storage(file, webkit::CookiePersistentStorage::Sqlite);
    }
    session.set_itp_enabled(true);
    if let Some(manager) = session.website_data_manager() {
        manager.set_favicons_enabled(true);
    }
    session
}

fn profile_folders(account: &str) -> (PathBuf, PathBuf) {
    let folder = |base: PathBuf| {
        let base = base.join("denden");
        if account.is_empty() { base } else { base.join("accounts").join(account) }
    };
    (folder(glib::user_data_dir()), folder(glib::user_cache_dir()))
}

/// Deletes the saved logins of accounts the user removed. `Store::removed`
/// only ever returns ids of extra accounts, never the shared profile.
pub fn delete_removed(store: &Store) -> bool {
    let mut all_gone = true;
    for id in store.removed() {
        let (data, cache) = profile_folders(&id);
        for folder in [data, cache] {
            if let Err(e) = std::fs::remove_dir_all(&folder)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("denden: could not delete {}: {e}", folder.display());
                all_gone = false;
            }
        }
    }
    all_gone
}

/// The folder holds login cookies, so only the user may read it.
fn make_private(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let done = std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)));
    if let Err(e) = done {
        eprintln!("denden: {}: {e}", folder.display());
    }
}

/// Local pages have their icon built in; websites bring their own.
fn local_icons() -> HashMap<&'static str, gdk::Texture> {
    SITES.iter().filter(|s| s.local).filter_map(|s| Some((s.id, ledger::icon()?))).collect()
}

/// WebKit cannot show SVG tab icons. Where a page offers only those (LinkedIn),
/// point it at the plain icon every one of these sites also has.
fn readable_icons() -> webkit::UserContentManager {
    let scripts = webkit::UserContentManager::new();
    scripts.add_script(&webkit::UserScript::new(
        "{ const icons = [...document.querySelectorAll('link[rel~=icon]')];
         const svg = l => l.type === 'image/svg+xml' || /\\.svg(\\?|$)/.test(l.href);
         if (icons.length && icons.every(svg)) {
             icons[0].type = 'image/x-icon';
             icons[0].href = '/favicon.ico';
         } }",
        webkit::UserContentInjectedFrames::TopFrame,
        webkit::UserScriptInjectionTime::End,
        &[],
        &[],
    ));
    scripts
}

fn web_settings() -> webkit::Settings {
    let settings = webkit::Settings::new();
    settings.set_enable_media_stream(true); // voice notes and camera, always asked first
    settings.set_enable_developer_extras(false);
    settings
}

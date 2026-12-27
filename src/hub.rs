//! The window: tab bar, one web view per site, and everything the sites may ask for.

use crate::{
    sites::{self, Dest, LoginSign, SITES, Site},
    store::Store,
    theme::Theme,
};
use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
use webkit6::{self as webkit, prelude::*};

/// A count that rises this soon after a page loads is old news, not a new message.
const SETTLE: Duration = Duration::from_secs(20);
/// Sites blink their titles, so a lower count must hold this long to be believed.
const BLINK: Duration = Duration::from_secs(3);

struct Page {
    index: usize,
    site: &'static Site,
    tab: gtk::ToggleButton,
    icon: gtk::Stack,
    favicon: gtk::Image,
    badge: gtk::Label,
    asks: gtk::Box,
    body: gtk::Stack,
    status_title: gtk::Label,
    status_text: gtk::Label,
    view: RefCell<Option<webkit::WebView>>,
    loaded_at: Cell<Option<Instant>>,
    /// Address that failed to load. Reloading would do nothing, so load it again.
    failed_url: RefCell<Option<String>>,
    count: Cell<u32>,
    /// Highest count already announced since the tab was last looked at.
    announced: Cell<u32>,
    last_site_note: Cell<Option<Instant>>,
    notes: RefCell<Vec<webkit::Notification>>,
    asking_notify: Cell<bool>,
    media_allowed: Cell<(bool, bool)>,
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
    pages: Vec<Rc<Page>>,
    current: Cell<usize>,
    session: webkit::NetworkSession,
    settings: webkit::Settings,
    downloading: RefCell<HashSet<PathBuf>>,
    store: Store,
    theme: Theme,
}

impl Hub {
    pub fn new(app: &gtk::Application, wanted: Option<usize>) -> Rc<Self> {
        let store = Store::open();
        let theme = Theme::new();

        let (width, height) = store.window_size();
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Social Hub")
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

        let pages: Vec<_> = SITES.iter().enumerate().map(|(i, s)| Rc::new(Page::new(i, s))).collect();
        for page in &pages {
            page.tab.set_group(pages.first().filter(|p| p.index != page.index).map(|p| &p.tab));
            bar.append(&page.tab);
            stack.add_named(&page.container(), Some(page.site.id));
        }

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
            pages,
            current: Cell::new(usize::MAX),
            session: open_session(),
            settings: web_settings(),
            downloading: RefCell::default(),
            store,
            theme,
        });
        hub.set_up_web_context();
        hub.set_up_actions();
        hub.set_up_window();
        hub.load_saved_icons();

        let first = wanted
            .or_else(|| hub.store.last_tab().and_then(|id| sites::index_of(&id)))
            .unwrap_or(0);
        hub.show(first);
        for page in hub.pages.iter().filter(|p| p.site.load_at_start) {
            hub.open(page);
        }
        hub
    }

    pub fn present(&self) {
        self.window.present();
    }

    fn page(&self) -> &Rc<Page> {
        &self.pages[self.current.get().min(self.pages.len() - 1)]
    }

    pub fn show(self: &Rc<Self>, index: usize) {
        let page = &self.pages[index];
        page.tab.set_active(true);
        if self.current.replace(index) != index {
            self.stack.set_visible_child_name(page.site.id);
            self.store.set_last_tab(page.site.id);
            self.window.set_title(Some(&format!("{} - Social Hub", page.site.name)));
        }
        self.open(page);
        self.update_back();
        self.mark_seen();
        if let Some(view) = &*page.view.borrow() {
            view.grab_focus();
        }
    }

    /// Creates the web view the first time a tab is needed.
    fn open(self: &Rc<Self>, page: &Rc<Page>) {
        if page.view.borrow().is_some() {
            return;
        }
        let view = webkit::WebView::builder()
            .network_session(&self.session)
            .settings(&self.settings)
            .user_content_manager(&readable_icons())
            .zoom_level(self.store.zoom(page.site.id))
            .vexpand(true)
            .hexpand(true)
            .build();
        view.set_background_color(&self.theme.page_background());
        self.wire(page, &view, None);
        self.wire_tab(page, &view);
        page.body.add_named(&view, Some("web"));
        page.body.set_visible_child_name("web");
        view.load_uri(page.site.home);
        page.view.replace(Some(view));
    }

    // ---- Window, actions, keys ------------------------------------------------

    fn set_up_window(self: &Rc<Self>) {
        for page in &self.pages {
            let hub = Rc::downgrade(self);
            let index = page.index;
            page.tab.connect_clicked(move |_| {
                if let Some(hub) = hub.upgrade() {
                    hub.show(index);
                }
            });

            let menu = gio::Menu::new();
            menu.append(Some("Notifications"), Some(&format!("win.notify-{}", page.site.id)));
            let rest = gio::Menu::new();
            for (label, action) in [("Reload", "reload-tab"), ("Home page", "home-tab")] {
                rest.append(Some(label), Some(&format!("win.{action}::{}", page.site.id)));
            }
            menu.append_section(None, &rest);
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            popover.set_parent(&page.tab);
            popover.set_has_arrow(false);
            let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
            click.connect_pressed(move |g, _, _, _| {
                g.set_state(gtk::EventSequenceState::Claimed);
                popover.popup();
            });
            page.tab.add_controller(click);
        }

        let hub = Rc::downgrade(self);
        self.toast_open.connect_clicked(move |_| {
            let Some(hub) = hub.upgrade() else { return };
            if let Some(path) = hub.toast_file.take() {
                gtk::FileLauncher::new(Some(&gio::File::for_path(path)))
                    .launch(Some(&hub.window), gio::Cancellable::NONE, |r| {
                        if let Err(e) = r {
                            eprintln!("social-hub: could not open file: {e}");
                        }
                    });
            }
            hub.toast.set_reveal_child(false);
            hub.toast.set_visible(false);
        });

        let hub = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |_| {
            if let Some(hub) = hub.upgrade() {
                hub.mark_seen();
            }
        });

        let hub = Rc::downgrade(self);
        self.theme.on_change(move || {
            let Some(hub) = hub.upgrade() else { return };
            hub.theme.apply();
            for page in &hub.pages {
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
                hub.app.quit();
            }
            glib::Propagation::Proceed
        });

        // Ask about notifications once the user has logged in to a site.
        let hub = Rc::downgrade(self);
        glib::timeout_add_seconds_local(4, move || {
            let Some(hub) = hub.upgrade() else { return glib::ControlFlow::Break };
            for page in &hub.pages {
                hub.check_login(page);
            }
            glib::ControlFlow::Continue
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

    /// An action whose parameter is a site id.
    fn site_action(
        self: &Rc<Self>,
        map: &impl IsA<gio::ActionMap>,
        name: &str,
        run: impl Fn(&Rc<Self>, usize) + 'static,
    ) {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let hub = Rc::downgrade(self);
        action.connect_activate(move |_, id| {
            let index = id.and_then(|v| v.str()).and_then(sites::index_of);
            if let (Some(hub), Some(index)) = (hub.upgrade(), index) {
                run(&hub, index);
            }
        });
        map.add_action(&action);
    }

    fn set_up_actions(self: &Rc<Self>) {
        self.action("quit", &["<Ctrl>q"], |h| h.window.close());
        self.action("reload", &["<Ctrl>r", "F5"], |h| h.reload(h.page()));
        self.action("back", &["<Alt>Left"], |h| {
            if let Some(v) = &*h.page().view.borrow() {
                v.go_back();
            }
        });
        self.action("next", &["<Ctrl>Page_Down"], |h| {
            h.show((h.current.get() + 1) % h.pages.len());
        });
        self.action("previous", &["<Ctrl>Page_Up"], |h| {
            h.show((h.current.get() + h.pages.len() - 1) % h.pages.len());
        });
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

        self.site_action(&self.window, "tab", |h, i| h.show(i));
        self.site_action(&self.window, "reload-tab", |h, i| h.reload(&h.pages[i]));
        self.site_action(&self.window, "home-tab", |h, i| {
            h.show(i);
            h.load(&h.pages[i], SITES[i].home);
        });
        // Clicked desktop notifications arrive on the application.
        self.site_action(&self.app, "open-tab", |h, i| {
            h.show(i);
            h.present();
        });

        for page in &self.pages {
            let id = page.site.id;
            self.app.set_accels_for_action(&format!("win.tab::{id}"), &[&format!("<Ctrl>{}", page.index + 1)]);

            let on = self.store.notify(id).unwrap_or(false);
            let action = gio::SimpleAction::new_stateful(&format!("notify-{id}"), None, &on.to_variant());
            let hub = Rc::downgrade(self);
            action.connect_activate(move |a, _| {
                let on = !a.state().and_then(|s| s.get()).unwrap_or(false);
                if let Some(hub) = hub.upgrade() {
                    hub.set_notify(id, on);
                }
            });
            self.window.add_action(&action);
        }
    }

    fn zoom(&self, change: impl Fn(f64) -> f64) {
        let page = self.page();
        if let Some(view) = &*page.view.borrow() {
            let level = (change(view.zoom_level()) * 10.0).round().clamp(5.0, 30.0) / 10.0;
            view.set_zoom_level(level);
            self.store.set_zoom(page.site.id, level);
        }
    }

    fn reload(self: &Rc<Self>, page: &Rc<Page>) {
        self.open(page);
        if let Some(url) = page.failed_url.take() {
            self.load(page, &url);
        } else if let Some(view) = &*page.view.borrow() {
            page.body.set_visible_child_name("web");
            view.reload();
        }
    }

    fn load(&self, page: &Page, url: &str) {
        if let Some(view) = &*page.view.borrow() {
            page.body.set_visible_child_name("web");
            view.load_uri(url);
        }
    }

    fn update_back(&self) {
        let can = self.page().view.borrow().as_ref().is_some_and(|v| v.can_go_back());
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
                self.show(i);
                self.load(&self.pages[i], url);
            }
            Dest::Browser => {
                let context = WidgetExt::display(&self.window).app_launch_context();
                gio::AppInfo::launch_default_for_uri_async(
                    url, Some(&context), gio::Cancellable::NONE, |r| {
                        if let Err(e) = r {
                            eprintln!("social-hub: could not open the browser: {e}");
                        }
                    });
            }
            Dest::Blocked => eprintln!("social-hub: blocked a link this app cannot open"),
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
        let p = page.clone();
        view.connect_favicon_notify(move |v| p.set_icon(v.favicon().as_ref()));

        let p = page.clone();
        view.connect_is_loading_notify(move |v| p.set_busy(v.is_loading()));

        let (hub, p) = (Rc::downgrade(self), page.clone());
        view.connect_title_notify(move |_| {
            if let Some(hub) = hub.upgrade() {
                hub.title_changed(&p);
            }
        });

        let hub = Rc::downgrade(self);
        view.connect_uri_notify(move |_| {
            if let Some(hub) = hub.upgrade() {
                hub.update_back();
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
                p.set_status(&format!("{} did not load", p.site.name), error.message());
            }
            true
        });

        let p = page.clone();
        view.connect_web_process_terminated(move |_, reason| {
            let why = match reason {
                webkit::WebProcessTerminationReason::ExceededMemoryLimit => "The page used too much memory.",
                _ => "The page stopped unexpectedly.",
            };
            p.set_status(&format!("{} closed", p.site.name), why);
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
        self.window.is_active() && self.current.get() == page.index
    }

    fn mark_seen(&self) {
        let page = self.page();
        if self.is_watching(page) {
            page.announced.set(page.count.get());
            page.notes.borrow_mut().clear();
            self.app.withdraw_notification(page.site.id);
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
                hub.notify(&page, page.site.name, &format!("{count} unread"));
            }
        });
    }

    fn site_notification(&self, page: &Page, note: &webkit::Notification) {
        page.last_site_note.set(Some(Instant::now()));
        if self.is_watching(page) {
            return;
        }
        let title = note.title().filter(|t| !t.is_empty());
        self.notify(
            page,
            title.as_deref().unwrap_or(page.site.name),
            note.body().as_deref().unwrap_or_default(),
        );
        page.notes.replace(vec![note.clone()]);
    }

    /// One notification per site at a time: a newer one replaces the older.
    fn notify(&self, page: &Page, title: &str, body: &str) {
        if self.store.notify(page.site.id) != Some(true) {
            return;
        }
        let note = gio::Notification::new(title);
        note.set_body(Some(body));
        note.set_icon(&gio::ThemedIcon::new(crate::APP_ID));
        note.set_default_action_and_target_value("app.open-tab", Some(&page.site.id.to_variant()));
        self.app.send_notification(Some(page.site.id), &note);
    }

    fn set_notify(&self, id: &str, on: bool) {
        self.store.set_notify(id, on);
        if let Some(a) = self.window.lookup_action(&format!("notify-{id}")).and_downcast::<gio::SimpleAction>() {
            a.set_state(&on.to_variant());
        }
        if !on {
            self.app.withdraw_notification(id);
        }
    }

    fn check_login(self: &Rc<Self>, page: &Rc<Page>) {
        if page.asking_notify.get() || self.store.notify(page.site.id).is_some() {
            return;
        }
        let Some(view) = page.view.borrow().clone() else { return };
        let (hub, p) = (Rc::downgrade(self), page.clone());
        let answer = move |logged_in: bool| {
            if let (true, Some(hub)) = (logged_in, hub.upgrade()) {
                hub.ask_notify(&p);
            }
        };
        match page.site.login_sign {
            LoginSign::Cookie(name) => {
                let Some(cookies) = self.session.cookie_manager() else { return };
                cookies.cookies(page.site.home, gio::Cancellable::NONE, move |found| {
                    let found = found.unwrap_or_default();
                    answer(found.into_iter().any(|mut c| c.name().is_some_and(|n| n == name)));
                });
            }
            LoginSign::Script(script) => {
                let ours = view.uri().is_some_and(|u| sites::classify(page.site, &u) == Dest::Here);
                if ours {
                    view.evaluate_javascript(script, Some("social-hub"), None, gio::Cancellable::NONE, move |r| {
                        answer(r.is_ok_and(|v| v.to_boolean()));
                    });
                }
            }
        }
    }

    fn ask_notify(self: &Rc<Self>, page: &Rc<Page>) {
        if page.asking_notify.get() || self.store.notify(page.site.id).is_some() {
            return;
        }
        page.asking_notify.set(true);
        let (hub, p) = (Rc::downgrade(self), page.clone());
        page.ask(
            &format!("Show desktop notifications from {}? You can change this by right-clicking its tab.", page.site.name),
            ("No", "Yes"),
            page.site.suggest_notify,
            move |yes| {
                p.asking_notify.set(false);
                if let Some(hub) = hub.upgrade() {
                    hub.set_notify(p.site.id, yes);
                }
            },
        );
    }

    // ---- Permissions -----------------------------------------------------------

    fn permission(self: &Rc<Self>, page: &Rc<Page>, request: &webkit::PermissionRequest) -> bool {
        if request.is::<webkit::NotificationPermissionRequest>() {
            // The site may always send; `notify` drops what the user switched
            // off. That way the switch works at once, without a reload.
            request.allow();
            self.ask_notify(page);
        } else if let Some(media) = request.downcast_ref::<webkit::UserMediaPermissionRequest>() {
            let (mic, camera) = (media.is_for_audio_device(), media.is_for_video_device());
            let (mic_ok, camera_ok) = page.media_allowed.get();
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
                let (p, request) = (page.clone(), request.clone());
                page.ask(
                    &format!("Let {} use your {what} until you close Social Hub?", page.site.name),
                    ("Don't allow", "Allow"),
                    true,
                    move |yes| {
                        if yes {
                            p.media_allowed.set((mic_ok || mic, camera_ok || camera));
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

    // ---- Session: icons, permissions known at start, downloads --------------------

    fn set_up_web_context(self: &Rc<Self>) {
        if let Some(context) = webkit::WebContext::default() {
            context.set_spell_checking_enabled(true);
            let hub = Rc::downgrade(self);
            context.connect_initialize_notification_permissions(move |context| {
                let Some(hub) = hub.upgrade() else { return };
                let origins: Vec<_> = SITES
                    .iter()
                    .filter(|s| hub.store.notify(s.id).is_some())
                    .map(|s| webkit::SecurityOrigin::for_uri(s.home))
                    .collect();
                context.initialize_notification_permissions(&origins.iter().collect::<Vec<_>>(), &[]);
            });
        }
        let hub = Rc::downgrade(self);
        self.session.connect_download_started(move |_, download| {
            if let Some(hub) = hub.upgrade() {
                hub.download(download);
            }
        });
    }

    /// Icons saved by earlier runs, for tabs that are not loaded yet.
    fn load_saved_icons(&self) {
        let Some(icons) = self.session.website_data_manager().and_then(|m| m.favicon_database()) else { return };
        for page in &self.pages {
            let page = page.clone();
            icons.favicon(page.site.home, gio::Cancellable::NONE, move |icon| {
                if let Ok(icon) = icon {
                    page.set_icon(Some(&icon));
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
                eprintln!("social-hub: {}: {e}", folder.display());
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
    fn new(index: usize, site: &'static Site) -> Self {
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
        let content = gtk::Box::builder().spacing(8).build();
        content.append(&icon);
        content.append(&gtk::Label::new(Some(site.name)));
        content.append(&badge);
        let tab = gtk::ToggleButton::builder()
            .child(&content)
            .focus_on_click(false)
            .tooltip_text(format!("{} (Ctrl+{})", site.name, index + 1))
            .build();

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

        Self {
            index,
            site,
            tab,
            icon,
            favicon,
            badge,
            asks: gtk::Box::new(gtk::Orientation::Vertical, 0),
            body,
            status_title,
            status_text,
            view: RefCell::default(),
            loaded_at: Cell::default(),
            failed_url: RefCell::default(),
            count: Cell::default(),
            announced: Cell::default(),
            last_site_note: Cell::default(),
            notes: RefCell::default(),
            asking_notify: Cell::default(),
            media_allowed: Cell::default(),
        }
    }

    fn container(&self) -> gtk::Box {
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.append(&self.asks);
        container.append(&self.body);
        container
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

/// One profile for all sites, kept between runs.
fn open_session() -> webkit::NetworkSession {
    let data = glib::user_data_dir().join("social-hub");
    let cache = glib::user_cache_dir().join("social-hub");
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

/// The folder holds login cookies, so only the user may read it.
fn make_private(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let done = std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)));
    if let Err(e) = done {
        eprintln!("social-hub: {}: {e}", folder.display());
    }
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

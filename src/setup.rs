//! The start screen: which accounts to open, what they are called, and which
//! of them may notify.

use crate::{
    accounts::{Account, tidy},
    sites::{SITES, Site},
};
use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Row {
    account: Account,
    widget: gtk::Box,
    name: gtk::Entry,
    open: gtk::ToggleButton,
    notify: gtk::ToggleButton,
}

pub struct Setup {
    root: gtk::ScrolledWindow,
    rows: RefCell<Vec<Row>>,
    groups: Vec<gtk::Box>,
    columns: [gtk::SizeGroup; 5],
    icons: Icons,
    start: gtk::Button,
    next_number: Cell<u32>,
}

/// Finds the icon of a site, when one is known.
type Icons = Box<dyn Fn(&Site) -> Option<gdk::Texture>>;

/// What the user decided: the accounts and the next free account number.
type Choice = (Vec<Account>, u32);

/// Used instead of `gtk::Switch`, which moves its knob in a fixed 100 ms and
/// changes colour only afterwards. Here the stylesheet animates both together.
fn switch(on: bool, label: &str) -> gtk::ToggleButton {
    let knob = gtk::Box::builder()
        .css_classes(["knob"])
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Center)
        .build();
    let s = gtk::ToggleButton::builder()
        .child(&knob)
        .active(on)
        .css_classes(["switch"])
        .accessible_role(gtk::AccessibleRole::Switch)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Center)
        .build();
    s.update_property(&[gtk::accessible::Property::Label(label)]);
    let tell = |s: &gtk::ToggleButton| {
        let checked = if s.is_active() { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False };
        s.update_state(&[gtk::accessible::State::Checked(checked)]);
    };
    tell(&s);
    s.connect_active_notify(tell);
    s
}

impl Setup {
    /// `done` gets `None` when the user cancels, which the first time they cannot.
    pub fn new(
        accounts: Vec<Account>,
        next_number: u32,
        first_time: bool,
        icons: impl Fn(&Site) -> Option<gdk::Texture> + 'static,
        done: impl Fn(Option<Choice>) + 'static,
    ) -> Rc<Self> {
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["setup"])
            .build();
        let (title, text) = if first_time {
            ("Welcome to Social Hub", "Choose the apps you want to open and which of them may notify you.")
        } else {
            ("Apps and accounts", "An app you switch off keeps its login. Its tab is only hidden.")
        };
        card.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["title"]).build());
        card.append(&gtk::Label::builder().label(text).xalign(0.0).css_classes(["muted"]).build());

        let columns = [(); 5].map(|()| gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal));
        let heads = gtk::Box::builder().spacing(14).css_classes(["row", "heads"]).build();
        for (text, column) in ["App", "Name", "Open", "Notify", ""].iter().zip(&columns) {
            let head = gtk::Label::builder().label(*text).xalign(0.0).css_classes(["muted"]).build();
            column.add_widget(&head);
            heads.append(&head);
        }
        card.append(&heads);

        let groups: Vec<_> = SITES.iter().map(|_| gtk::Box::new(gtk::Orientation::Vertical, 0)).collect();
        for group in &groups {
            card.append(group);
        }

        let start = gtk::Button::with_label(if first_time { "Start" } else { "Save" });
        start.add_css_class("suggested");
        let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).css_classes(["buttons"]).build();
        let cancel = gtk::Button::with_label("Cancel");
        cancel.set_visible(!first_time);
        buttons.append(&cancel);
        buttons.append(&start);
        card.append(&buttons);

        let root = gtk::ScrolledWindow::builder().child(&card).vexpand(true).hexpand(true).build();
        let setup = Rc::new(Self {
            root,
            rows: RefCell::default(),
            groups,
            columns,
            icons: Box::new(icons),
            start,
            next_number: Cell::new(next_number),
        });
        for account in accounts {
            setup.add_row(account, true);
        }
        setup.check();

        let done = Rc::new(done);
        let (s, d) = (Rc::downgrade(&setup), done.clone());
        setup.start.connect_clicked(move |_| {
            if let Some(setup) = s.upgrade() {
                d(Some(setup.choice()));
            }
        });
        let d = done.clone();
        cancel.connect_clicked(move |_| d(None));
        if !first_time {
            let keys = gtk::ShortcutController::new();
            keys.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string("Escape"),
                Some(gtk::CallbackAction::new(move |_, _| {
                    done(None);
                    glib::Propagation::Stop
                })),
            ));
            setup.root.add_controller(keys);
        }
        setup
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.root
    }

    pub fn focus(&self) {
        self.start.grab_focus();
    }

    /// `saved` rows may hold a login, so removing one asks first.
    fn add_row(self: &Rc<Self>, account: Account, saved: bool) -> gtk::Entry {
        let site = account.site;
        let app = gtk::Box::builder().spacing(10).build();
        match (self.icons)(site) {
            Some(icon) => {
                app.append(&gtk::Image::builder().paintable(&icon).pixel_size(20).build());
            }
            None => app.append(
                &gtk::Label::builder()
                    .label(&site.name[..1])
                    .css_classes(["letter"])
                    .valign(gtk::Align::Center)
                    .build(),
            ),
        }
        app.append(&gtk::Label::new(Some(site.name)));

        let name = gtk::Entry::builder()
            .text(&account.name)
            .placeholder_text("Personal, Business…")
            .max_length(30)
            .width_chars(20)
            .valign(gtk::Align::Center)
            .build();
        name.update_property(&[gtk::accessible::Property::Label(&format!("Name for this {} account", site.name))]);
        let switch = |on: bool, what: &str| switch(on, &format!("{what} {}", site.name));
        let open = switch(account.open, "Open");
        let notify = switch(account.notify, "Notifications from");

        let extra = account.is_extra();
        let button = gtk::Button::builder()
            .label(if extra { "Remove" } else { "Add account" })
            .valign(gtk::Align::Center)
            .build();
        if site.local {
            name.set_visible(false);
            notify.set_visible(false);
            button.set_visible(false);
        }
        let widget = gtk::Box::builder().spacing(14).css_classes(["row"]).build();
        let cells: [&gtk::Widget; 5] = [
            app.upcast_ref(), name.upcast_ref(), open.upcast_ref(), notify.upcast_ref(), button.upcast_ref(),
        ];
        for (cell, column) in cells.into_iter().zip(&self.columns) {
            // Switches must not stretch, so a box fills the column for them.
            let slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            slot.append(cell);
            column.add_widget(&slot);
            widget.append(&slot);
        }

        let s = Rc::downgrade(self);
        open.connect_active_notify(move |_| {
            if let Some(setup) = s.upgrade() {
                setup.check();
            }
        });
        let s = Rc::downgrade(self);
        name.connect_activate(move |_| {
            if let Some(setup) = s.upgrade() {
                setup.start.emit_clicked();
            }
        });
        let (s, id, label) = (Rc::downgrade(self), account.id.clone(), account.label());
        button.connect_clicked(move |button| {
            let Some(setup) = s.upgrade() else { return };
            if !extra {
                let number = setup.next_number.get();
                setup.next_number.set(number + 1);
                setup.add_row(Account::extra(site, number), false).grab_focus();
                setup.check();
            } else if !saved {
                setup.remove_row(&id);
            } else {
                let dialog = gtk::AlertDialog::builder()
                    .modal(true)
                    .message(format!("Remove {label}?"))
                    .detail("This deletes its saved login and data on this computer. The account itself is not affected.")
                    .buttons(["Cancel", "Remove"])
                    .cancel_button(0)
                    .default_button(0)
                    .build();
                let window = button.root().and_downcast::<gtk::Window>();
                let id = id.clone();
                dialog.choose(window.as_ref(), gio::Cancellable::NONE, move |answer| {
                    if answer == Ok(1) {
                        setup.remove_row(&id);
                    }
                });
            }
        });

        let index = SITES.iter().position(|s| s.id == site.id).unwrap_or(0);
        self.groups[index].append(&widget);
        self.rows.borrow_mut().push(Row { account, widget, name: name.clone(), open, notify });
        name
    }

    fn remove_row(&self, id: &str) {
        self.rows.borrow_mut().retain(|row| {
            let keep = row.account.id != id;
            if !keep && let Some(parent) = row.widget.parent().and_downcast::<gtk::Box>() {
                parent.remove(&row.widget);
            }
            keep
        });
        self.check();
    }

    /// At least one app must be open, and a closed one cannot notify.
    fn check(&self) {
        let rows = self.rows.borrow();
        for row in rows.iter() {
            row.notify.set_sensitive(row.open.is_active());
        }
        self.start.set_sensitive(rows.iter().any(|r| r.open.is_active()));
    }

    fn choice(&self) -> Choice {
        let rows = self.rows.borrow();
        // Tabs follow the order of the site list, then the order of adding.
        let mut accounts: Vec<_> = SITES
            .iter()
            .flat_map(|site| rows.iter().filter(move |r| r.account.site.id == site.id))
            .map(|r| Account {
                name: r.name.text().into(),
                open: r.open.is_active(),
                notify: r.notify.is_active(),
                ..r.account.clone()
            })
            .collect();
        tidy(&mut accounts);
        (accounts, self.next_number.get())
    }
}

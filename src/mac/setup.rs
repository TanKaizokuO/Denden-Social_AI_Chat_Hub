//! The start screen: which accounts to open, what they are called, and which
//! of them may notify. Adding or removing one builds the screen again.

use super::{Hub, page::insets};
use crate::{
    accounts::{Account, tidy},
    sites::SITES,
};
use objc2::{MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSObjectProtocol, NSString, ns_string};

define_class!(
    /// Lets the list start at the top when it is longer than the window.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "DendenFlipped"]
    struct Flipped;

    unsafe impl NSObjectProtocol for Flipped {}

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

struct Row {
    account: Account,
    /// Whether it may hold a login, so removing it asks first.
    saved: bool,
    name: Retained<NSTextField>,
    open: Retained<NSSwitch>,
    notify: Retained<NSSwitch>,
}

pub struct Setup {
    pub root: Retained<NSScrollView>,
    pub first_time: bool,
    pub next_number: u32,
    /// The account that was just added, whose name comes next.
    added: Option<usize>,
    rows: Vec<Row>,
    start: Retained<NSButton>,
}

impl Setup {
    /// Each account comes with whether it was saved before.
    pub fn new(hub: &Hub, accounts: Vec<(Account, bool)>, next_number: u32, first_time: bool) -> Self {
        let mtm = hub.mtm();
        let label = |text: &str, muted: bool| {
            let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
            if muted {
                label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            }
            label
        };
        let button = |text: &str, action, tag: usize| {
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(&NSString::from_str(text), Some(hub), Some(action), mtm)
            };
            button.setTag(tag as isize);
            button
        };
        let switch = |on: bool, tag: usize, what: String| {
            let switch = NSSwitch::new(mtm);
            switch.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
            switch.setTag(tag as isize);
            unsafe {
                switch.setTarget(Some(hub));
                switch.setAction(Some(sel!(setupChanged:)));
            }
            switch.setAccessibilityLabel(Some(&NSString::from_str(&what)));
            switch
        };

        let heads = ["App", "Name", "Open", "Notify", ""].map(|t| label(t, true));
        let heads: Vec<&NSView> = heads.iter().map(|l| &***l as &NSView).collect();
        let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&[NSArray::from_slice(&heads)]), mtm);
        grid.setRowSpacing(10.0);
        grid.setColumnSpacing(16.0);
        grid.setRowAlignment(NSGridRowAlignment::None);
        grid.setYPlacement(NSGridCellPlacement::Center);

        let mut rows = Vec::new();
        for (tag, (account, saved)) in accounts.into_iter().enumerate() {
            let site = account.site;
            let app = label(site.name, false);
            let app = match hub.icon(site.id) {
                Some(icon) => {
                    let image = NSImageView::imageViewWithImage(&icon, mtm);
                    NSStackView::stackViewWithViews(&NSArray::from_slice(&[&**image as &NSView, &app]), mtm)
                }
                None => NSStackView::stackViewWithViews(&NSArray::from_slice(&[&**app as &NSView]), mtm),
            };
            let name = NSTextField::textFieldWithString(&NSString::from_str(&account.name), mtm);
            name.setPlaceholderString(Some(ns_string!("Personal, Business…")));
            name.setAccessibilityLabel(Some(&NSString::from_str(&format!("Name for this {} account", site.name))));
            name.widthAnchor().constraintEqualToConstant(190.0).setActive(true);
            let open = switch(account.open, tag, format!("Open {}", site.name));
            let notify = switch(account.notify, tag, format!("Notifications from {}", site.name));
            let more = if account.is_extra() {
                button("Remove", sel!(setupRemove:), tag)
            } else {
                button("Add Account", sel!(setupAdd:), tag)
            };
            grid.addRowWithViews(&NSArray::from_slice(&[&**app as &NSView, &name, &open, &notify, &more]));
            rows.push(Row { account, saved, name, open, notify });
        }

        let (title, text) = if first_time {
            ("Welcome to Denden", "Choose the apps you want to open and which of them may notify you.")
        } else {
            ("Apps and accounts", "An app you switch off keeps its login. Its tab is only hidden.")
        };
        let title = label(title, false);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(20.0)));
        let text = label(text, true);
        let start = button(if first_time { "Start" } else { "Save" }, sel!(setupSave:), 0);
        start.setKeyEquivalent(ns_string!("\r"));
        let cancel = button("Cancel", sel!(setupCancel:), 0);
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setHidden(first_time);
        let buttons = NSStackView::stackViewWithViews(&NSArray::new(), mtm);
        buttons.addView_inGravity(&cancel, NSStackViewGravity::Trailing);
        buttons.addView_inGravity(&start, NSStackViewGravity::Trailing);

        let card = NSStackView::stackViewWithViews(
            &NSArray::from_slice(&[&**title as &NSView, &text, &grid, &buttons]), mtm,
        );
        card.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        card.setAlignment(NSLayoutAttribute::Leading);
        card.setSpacing(8.0);
        card.setCustomSpacing_afterView(22.0, &text);
        card.setCustomSpacing_afterView(22.0, &grid);
        card.setEdgeInsets(insets(28.0, 28.0));
        buttons.trailingAnchor().constraintEqualToAnchor(&grid.trailingAnchor()).setActive(true);

        let space: Retained<Flipped> = unsafe { msg_send![super(Flipped::alloc(mtm).set_ivars(())), init] };
        space.setTranslatesAutoresizingMaskIntoConstraints(false);
        card.setTranslatesAutoresizingMaskIntoConstraints(false);
        space.addSubview(&card);
        let root = NSScrollView::new(mtm);
        root.setHasVerticalScroller(true);
        root.setAutohidesScrollers(true);
        root.setDrawsBackground(false);
        root.setDocumentView(Some(&space));
        let clip = root.contentView();
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            space.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
            space.trailingAnchor().constraintEqualToAnchor(&clip.trailingAnchor()),
            space.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
            space.heightAnchor().constraintGreaterThanOrEqualToAnchor(&clip.heightAnchor()),
            card.centerXAnchor().constraintEqualToAnchor(&space.centerXAnchor()),
            card.centerYAnchor().constraintEqualToAnchor(&space.centerYAnchor()),
            card.topAnchor().constraintGreaterThanOrEqualToAnchor(&space.topAnchor()),
        ]));

        let setup = Self { root, first_time, next_number, added: None, rows, start };
        setup.check();
        setup
    }

    /// At least one app must be open, and a closed one cannot notify.
    pub fn check(&self) {
        for row in &self.rows {
            row.notify.setEnabled(is_on(&row.open));
        }
        self.start.setEnabled(self.rows.iter().any(|r| is_on(&r.open)));
    }

    /// The accounts as they are on screen now.
    fn now(&self) -> Vec<(Account, bool)> {
        self.rows
            .iter()
            .map(|r| {
                let name = r.name.stringValue().to_string().chars().take(30).collect();
                (Account { name, open: is_on(&r.open), notify: is_on(&r.notify), ..r.account.clone() }, r.saved)
            })
            .collect()
    }

    /// The screen with one more account of the same site as row `row`, below the others.
    pub fn with_another(&self, hub: &Hub, row: usize) -> Self {
        let mut accounts = self.now();
        let site = self.rows[row].account.site;
        let at = accounts.iter().rposition(|(a, _)| a.site.id == site.id).map_or(accounts.len(), |i| i + 1);
        accounts.insert(at, (Account::extra(site, self.next_number), false));
        Self { added: Some(at), ..Self::new(hub, accounts, self.next_number + 1, self.first_time) }
    }

    pub fn without(&self, hub: &Hub, row: usize) -> Self {
        let mut accounts = self.now();
        accounts.remove(row);
        Self::new(hub, accounts, self.next_number, self.first_time)
    }

    /// The label of a row's account, if removing it would delete a login.
    pub fn saved_label(&self, row: usize) -> Option<String> {
        self.rows.get(row).filter(|r| r.saved).map(|r| r.account.label())
    }

    pub fn focus(&self, window: &NSWindow) {
        if let Some(row) = self.added.and_then(|i| self.rows.get(i)) {
            window.makeFirstResponder(Some(&row.name));
        }
    }

    pub fn choice(&self) -> Vec<Account> {
        let now = self.now();
        // Tabs follow the order of the site list, then the order of adding.
        let mut accounts: Vec<_> = SITES
            .iter()
            .flat_map(|site| now.iter().filter(move |(a, _)| a.site.id == site.id))
            .map(|(a, _)| a.clone())
            .collect();
        tidy(&mut accounts);
        accounts
    }
}

fn is_on(switch: &NSSwitch) -> bool {
    switch.state() == NSControlStateValueOn
}

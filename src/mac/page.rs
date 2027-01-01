//! One account's tab: its button in the bar, its web view, and what is shown
//! when there is no page to show.

use super::Hub;
use crate::{
    accounts::Account,
    sites::{self, Site},
};
use objc2::{MainThreadOnly, rc::Retained, runtime::AnyObject, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSEdgeInsets, NSSize, NSString, ns_string};
use objc2_web_kit::WKWebView;
use std::{
    cell::{Cell, RefCell},
    time::Instant,
};

pub struct Page {
    /// The account's id. Unlike its label, it never changes.
    pub id: String,
    pub site: &'static Site,
    pub label: RefCell<String>,
    pub notify: Cell<bool>,
    pub tab: Retained<NSButton>,
    /// Holds the web view, or the message when a page did not load.
    pub body: Retained<NSView>,
    status: Retained<NSStackView>,
    status_title: Retained<NSTextField>,
    status_text: Retained<NSTextField>,
    pub view: RefCell<Option<Retained<WKWebView>>>,
    /// Address and history of an unloaded tab, to carry on where it was.
    pub state: RefCell<Option<Retained<AnyObject>>>,
    /// When the tab was last on screen, or loaded ahead of that.
    pub left_at: Cell<Instant>,
    pub loaded_at: Cell<Option<Instant>>,
    /// Address that failed to load. Reloading would do nothing, so load it again.
    pub failed_url: RefCell<Option<String>>,
    pub count: Cell<u32>,
    /// Highest count already announced since the tab was last looked at.
    pub announced: Cell<u32>,
    pub last_site_note: Cell<Option<Instant>>,
}

impl Page {
    pub fn new(hub: &Hub, account: &Account) -> Self {
        let mtm = hub.mtm();
        let tab = unsafe {
            NSButton::buttonWithTitle_target_action(ns_string!(""), Some(hub), Some(sel!(showTab:)), mtm)
        };
        tab.setButtonType(NSButtonType::PushOnPushOff);
        tab.setBezelStyle(NSBezelStyle::AccessoryBar);
        tab.setImagePosition(NSCellImagePosition::ImageLeading);
        tab.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        // Many tabs get narrower instead of leaving the window.
        tab.setContentCompressionResistancePriority_forOrientation(
            250.0, NSLayoutConstraintOrientation::Horizontal,
        );
        tab.widthAnchor().constraintGreaterThanOrEqualToConstant(44.0).setActive(true);

        let status_title = NSTextField::labelWithString(ns_string!(""), mtm);
        status_title.setFont(Some(&NSFont::boldSystemFontOfSize(17.0)));
        let status_text = NSTextField::labelWithString(ns_string!(""), mtm);
        status_text.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let retry = unsafe {
            NSButton::buttonWithTitle_target_action(ns_string!("Try Again"), Some(hub), Some(sel!(reload:)), mtm)
        };
        let status = NSStackView::stackViewWithViews(
            &NSArray::from_slice(&[&*status_title as &NSView, &status_text, &retry]), mtm,
        );
        status.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        status.setSpacing(12.0);
        status.setHidden(true);
        let body = NSView::new(mtm);
        center(&status, &body);

        Self {
            id: account.id.clone(),
            site: account.site,
            label: RefCell::default(),
            notify: Cell::default(),
            tab,
            body,
            status,
            status_title,
            status_text,
            view: RefCell::default(),
            state: RefCell::default(),
            left_at: Cell::new(Instant::now()),
            loaded_at: Cell::default(),
            failed_url: RefCell::default(),
            count: Cell::default(),
            announced: Cell::default(),
            last_site_note: Cell::default(),
        }
    }

    pub fn set_label(&self, label: &str, position: usize) {
        self.label.replace(label.into());
        self.show_title();
        let tip = match position {
            0..9 => format!("{label} (⌘{})", position + 1),
            _ => label.into(),
        };
        self.tab.setToolTip(Some(&NSString::from_str(&tip)));
    }

    fn show_title(&self) {
        let label = self.label.borrow();
        let title = match self.count.get() {
            0 => label.clone(),
            99.. => format!("{label} (99+)"),
            n => format!("{label} ({n})"),
        };
        self.tab.setTitle(&NSString::from_str(&title));
    }

    pub fn set_icon(&self, icon: Option<&NSImage>) {
        if let Some(icon) = icon {
            icon.setSize(NSSize::new(16.0, 16.0));
        }
        self.tab.setImage(icon);
    }

    pub fn title_count(&self) -> u32 {
        let title = self.view.borrow().as_ref().and_then(|v| unsafe { v.title() });
        sites::unread(&title.map(|t| t.to_string()).unwrap_or_default())
    }

    pub fn set_count(&self, count: u32) {
        self.count.set(count);
        self.show_title();
    }

    pub fn show_status(&self, title: &str, text: &str) {
        self.status_title.setStringValue(&NSString::from_str(title));
        self.status_text.setStringValue(&NSString::from_str(text));
        self.show_web(false);
    }

    pub fn show_web(&self, web: bool) {
        self.status.setHidden(web);
        if let Some(view) = &*self.view.borrow() {
            view.setHidden(!web);
        }
    }
}

/// Puts `view` over the whole of `parent`.
pub fn fill(view: &NSView, parent: &NSView) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    parent.addSubview(view);
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        view.leadingAnchor().constraintEqualToAnchor(&parent.leadingAnchor()),
        view.trailingAnchor().constraintEqualToAnchor(&parent.trailingAnchor()),
        view.topAnchor().constraintEqualToAnchor(&parent.topAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&parent.bottomAnchor()),
    ]));
}

fn center(view: &NSView, parent: &NSView) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    parent.addSubview(view);
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        view.centerXAnchor().constraintEqualToAnchor(&parent.centerXAnchor()),
        view.centerYAnchor().constraintEqualToAnchor(&parent.centerYAnchor()),
    ]));
}

pub fn insets(vertical: f64, horizontal: f64) -> NSEdgeInsets {
    NSEdgeInsets { top: vertical, left: horizontal, bottom: vertical, right: horizontal }
}

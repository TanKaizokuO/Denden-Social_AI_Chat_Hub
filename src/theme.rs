//! Colours. The built-in dark or light palette follows the desktop's setting;
//! ~/.config/social-hub/style.css, when present, can redefine any colour.

use crate::store::config_dir;
use gtk4::{self as gtk, CssProvider, gdk, gio, prelude::*};

const DARK: &str = include_str!("../data/dark.css");
const LIGHT: &str = include_str!("../data/light.css");
const STYLE: &str = include_str!("../data/style.css");
const SCHEMA: &str = "org.gnome.desktop.interface";

pub struct Theme {
    palette: CssProvider,
    user: CssProvider,
    desktop: Option<gio::Settings>,
}

impl Theme {
    pub fn new() -> Self {
        let display = gdk::Display::default().expect("no display");
        let add = |offset| {
            let p = CssProvider::new();
            // Above USER, because desktop themes often restyle all of GTK there.
            gtk::style_context_add_provider_for_display(
                &display, &p, gtk::STYLE_PROVIDER_PRIORITY_USER + offset,
            );
            p
        };
        add(1).load_from_string(STYLE);
        let (palette, user) = (add(2), add(3));
        let desktop = gio::SettingsSchemaSource::default()
            .and_then(|s| s.lookup(SCHEMA, true))
            .filter(|s| s.has_key("color-scheme"))
            .map(|_| gio::Settings::new(SCHEMA));
        let theme = Self { palette, user, desktop };
        theme.apply();
        theme
    }

    fn is_dark(&self) -> bool {
        self.desktop.as_ref().is_none_or(|s| s.string("color-scheme") != "prefer-light")
    }

    /// Reads the desktop setting and the user's colours again.
    pub fn apply(&self) {
        let dark = self.is_dark();
        // The websites see this as their light or dark preference.
        if let Some(s) = gtk::Settings::default() {
            s.set_gtk_application_prefer_dark_theme(dark);
        }
        self.palette.load_from_string(if dark { DARK } else { LIGHT });
        let file = config_dir().join("style.css");
        if file.exists() {
            self.user.load_from_path(&file);
        } else {
            self.user.load_from_string("");
        }
    }

    pub fn on_change(&self, f: impl Fn() + 'static) {
        if let Some(s) = &self.desktop {
            s.connect_changed(Some("color-scheme"), move |_, _| f());
        }
    }

    /// Shown behind a page until it paints, so dark mode never flashes white.
    pub fn page_background(&self) -> gdk::RGBA {
        if self.is_dark() { gdk::RGBA::new(0.07, 0.08, 0.11, 1.0) } else { gdk::RGBA::WHITE }
    }
}

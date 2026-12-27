//! Small settings file: last tab, window size, and per-site zoom and notifications.

use gtk4::glib::{self, KeyFile, KeyFileFlags};
use std::{cell::RefCell, fs, path::PathBuf};

pub struct Store {
    file: RefCell<KeyFile>,
    path: PathBuf,
}

pub fn config_dir() -> PathBuf {
    glib::user_config_dir().join("social-hub")
}

impl Store {
    pub fn open() -> Self {
        let path = config_dir().join("settings.ini");
        let file = KeyFile::new();
        if path.exists()
            && let Err(e) = file.load_from_file(&path, KeyFileFlags::NONE)
        {
            eprintln!("social-hub: ignoring unreadable {}: {e}", path.display());
        }
        Self { file: RefCell::new(file), path }
    }

    fn change(&self, edit: impl FnOnce(&KeyFile)) {
        edit(&self.file.borrow());
        let saved = fs::create_dir_all(config_dir())
            .map_err(|e| e.to_string())
            .and_then(|()| self.file.borrow().save_to_file(&self.path).map_err(|e| e.to_string()));
        if let Err(e) = saved {
            eprintln!("social-hub: could not save settings: {e}");
        }
    }

    pub fn last_tab(&self) -> Option<String> {
        self.file.borrow().string("window", "tab").ok().map(Into::into)
    }
    pub fn set_last_tab(&self, id: &str) {
        self.change(|f| f.set_string("window", "tab", id));
    }

    pub fn window_size(&self) -> (i32, i32) {
        let f = self.file.borrow();
        let get = |key, default| f.integer("window", key).ok().filter(|v| *v >= 300).unwrap_or(default);
        (get("width", 1200), get("height", 800))
    }
    pub fn set_window_size(&self, (w, h): (i32, i32)) {
        self.change(|f| {
            f.set_integer("window", "width", w);
            f.set_integer("window", "height", h);
        });
    }

    /// `None` means the user has not been asked yet.
    pub fn notify(&self, site: &str) -> Option<bool> {
        self.file.borrow().boolean(site, "notify").ok()
    }
    pub fn set_notify(&self, site: &str, on: bool) {
        self.change(|f| f.set_boolean(site, "notify", on));
    }

    pub fn zoom(&self, site: &str) -> f64 {
        self.file.borrow().double(site, "zoom").ok().filter(|z| z.is_finite()).unwrap_or(1.0).clamp(0.5, 3.0)
    }
    pub fn set_zoom(&self, site: &str, zoom: f64) {
        self.change(|f| f.set_double(site, "zoom", zoom));
    }
}

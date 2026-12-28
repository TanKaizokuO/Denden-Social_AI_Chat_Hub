//! Small settings file: last tab, window size, and the accounts with their choices.

use crate::{
    accounts::{Account, site_of},
    sites::{SITES, Site},
};
#[cfg(target_os = "macos")]
use crate::keyfile::{KeyFile, KeyFileFlags};
#[cfg(not(target_os = "macos"))]
use gtk4::glib::{self, KeyFile, KeyFileFlags};
use std::{cell::RefCell, fs, path::PathBuf};
#[cfg(not(target_os = "macos"))]
use std::{cell::OnceCell, sync::mpsc, thread};

pub struct Store {
    file: RefCell<KeyFile>,
    path: PathBuf,
    #[cfg(not(target_os = "macos"))]
    writer: OnceCell<mpsc::Sender<Job>>,
}

#[cfg(not(target_os = "macos"))]
enum Job {
    Save(String),
    /// Answered once everything sent before it is on the disk.
    Finish(mpsc::Sender<()>),
}

/// GLib waits until the disk has the file, which takes longer than a frame.
/// Tab switches save too, so that wait happens on a thread of its own.
#[cfg(not(target_os = "macos"))]
fn start_writer(path: PathBuf) -> mpsc::Sender<Job> {
    let (jobs, queue) = mpsc::channel();
    thread::spawn(move || {
        while let Ok(first) = queue.recv() {
            let (mut newest, mut waiting) = (None, Vec::new());
            for job in std::iter::once(first).chain(queue.try_iter()) {
                match job {
                    Job::Save(text) => newest = Some(text),
                    Job::Finish(done) => waiting.push(done),
                }
            }
            if let Some(text) = newest {
                let saved = fs::create_dir_all(path.parent().unwrap_or(&path))
                    .map_err(|e| e.to_string())
                    .and_then(|()| glib::file_set_contents(&path, text.as_bytes()).map_err(|e| e.to_string()));
                if let Err(e) = saved {
                    eprintln!("denden: could not save settings: {e}");
                }
            }
            for done in waiting {
                let _ = done.send(());
            }
        }
    });
    jobs
}

#[cfg(not(target_os = "macos"))]
pub fn config_dir() -> PathBuf {
    glib::user_config_dir().join("denden")
}

#[cfg(target_os = "macos")]
pub fn config_dir() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join("Library/Application Support/Denden")
}

fn is_offered(site: &Site) -> bool {
    #[cfg(not(target_os = "macos"))]
    let local = crate::ledger::available();
    #[cfg(target_os = "macos")]
    let local = false; // the Token Ledger is only on Linux so far
    !site.local || local
}

impl Store {
    pub fn open() -> Self {
        Self::read(config_dir().join("settings.ini"))
    }

    fn read(path: PathBuf) -> Self {
        let file = KeyFile::new();
        if path.exists()
            && let Err(e) = file.load_from_file(&path, KeyFileFlags::NONE)
        {
            eprintln!("denden: ignoring unreadable {}: {e}", path.display());
        }
        Self {
            file: RefCell::new(file),
            path,
            #[cfg(not(target_os = "macos"))]
            writer: OnceCell::new(),
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn change(&self, edit: impl FnOnce(&KeyFile)) {
        edit(&self.file.borrow());
        let text = self.file.borrow().to_data().into();
        let _ = self.writer.get_or_init(|| start_writer(self.path.clone())).send(Job::Save(text));
    }

    /// Waits until every change is on the disk. Has to run before the app quits.
    #[cfg(not(target_os = "macos"))]
    pub fn finish(&self) {
        if let Some(writer) = self.writer.get() {
            let (done, wait) = mpsc::channel();
            let _ = writer.send(Job::Finish(done));
            let _ = wait.recv();
        }
    }

    #[cfg(target_os = "macos")]
    fn change(&self, edit: impl FnOnce(&KeyFile)) {
        edit(&self.file.borrow());
        let saved = fs::create_dir_all(config_dir())
            .map_err(|e| e.to_string())
            .and_then(|()| self.file.borrow().save_to_file(&self.path).map_err(|e| e.to_string()));
        if let Err(e) = saved {
            eprintln!("denden: could not save settings: {e}");
        }
    }

    pub fn last_tab(&self) -> Option<String> {
        self.file.borrow().string("window", "tab").ok().map(|s| s.to_string())
    }
    pub fn set_last_tab(&self, id: &str) {
        self.change(|f| f.set_string("window", "tab", id));
    }

    #[cfg(not(target_os = "macos"))] // macOS keeps it itself
    pub fn window_size(&self) -> (i32, i32) {
        let f = self.file.borrow();
        let get = |key, default| f.integer("window", key).ok().filter(|v| *v >= 300).unwrap_or(default);
        (get("width", 1200), get("height", 800))
    }
    #[cfg(not(target_os = "macos"))]
    pub fn set_window_size(&self, (w, h): (i32, i32)) {
        self.change(|f| {
            f.set_integer("window", "width", w);
            f.set_integer("window", "height", h);
        });
    }

    /// `None` until the user has been through the start screen once.
    pub fn accounts(&self) -> Option<Vec<Account>> {
        let f = self.file.borrow();
        let ids = f.string("accounts", "list").ok()?;
        let accounts = ids.split(',').filter_map(|id| {
            Some(Account {
                id: id.into(),
                site: site_of(id)?,
                name: f.string(id, "name").map(|s| s.to_string()).unwrap_or_default(),
                open: f.boolean(id, "open").unwrap_or(true),
                notify: f.boolean(id, "notify").unwrap_or(false),
            })
        });
        let mut accounts: Vec<_> = accounts.filter(|a| is_offered(a.site)).collect();
        if accounts.is_empty() {
            return None;
        }
        // A site the user switched off is still listed. One that is not listed
        // came with a newer version, so show it.
        for site in SITES.iter().filter(|s| is_offered(s)) {
            if !accounts.iter().any(|a| a.id == site.id) {
                accounts.push(Account::first(site));
            }
        }
        Some(accounts)
    }

    /// What the start screen shows the first time. Keeps notification choices
    /// made in versions that had no start screen.
    pub fn suggested_accounts(&self) -> Vec<Account> {
        let f = self.file.borrow();
        let known = |s: &Site| f.boolean(s.id, "notify").unwrap_or(s.suggest_notify);
        SITES.iter().filter(|s| is_offered(s)).map(|s| Account { notify: known(s), ..Account::first(s) }).collect()
    }

    /// The number for the next extra account. It only ever goes up.
    pub fn next_number(&self) -> u32 {
        self.file.borrow().integer("accounts", "next").ok().and_then(|n| n.try_into().ok()).unwrap_or(2).max(2)
    }

    pub fn set_accounts(&self, accounts: &[Account], next_number: u32) {
        let old = self.accounts().unwrap_or_default();
        let mut removed = self.removed();
        removed.extend(old.into_iter().filter(|o| accounts.iter().all(|a| a.id != o.id)).map(|o| o.id));
        self.change(|f| {
            for id in &removed {
                let _ = f.remove_group(id);
            }
            f.set_string("accounts", "removed", &removed.join(","));
            f.set_string("accounts", "list", &accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(","));
            f.set_integer("accounts", "next", next_number as i32);
            for a in accounts {
                f.set_string(&a.id, "name", &a.name);
                f.set_boolean(&a.id, "open", a.open);
                f.set_boolean(&a.id, "notify", a.notify);
            }
        });
    }

    /// Removed extra accounts whose saved login still has to be deleted.
    pub fn removed(&self) -> Vec<String> {
        let list = self.file.borrow().string("accounts", "removed").unwrap_or_default();
        list.split(',').filter(|id| site_of(id).is_some_and(|s| s.id != *id)).map(|s| s.to_string()).collect()
    }
    pub fn clear_removed(&self) {
        self.change(|f| f.set_string("accounts", "removed", ""));
    }

    pub fn set_notify(&self, id: &str, on: bool) {
        self.change(|f| f.set_boolean(id, "notify", on));
    }

    /// Whether the account may use the microphone and the camera without asking.
    pub fn media(&self, id: &str) -> (bool, bool) {
        let f = self.file.borrow();
        let get = |key| f.boolean(id, key).unwrap_or(false);
        (get("microphone"), get("camera"))
    }
    pub fn set_media(&self, id: &str, (mic, camera): (bool, bool)) {
        self.change(|f| {
            f.set_boolean(id, "microphone", mic);
            f.set_boolean(id, "camera", camera);
        });
    }

    /// Which of the Google accounts signed in to this profile the tab uses.
    pub fn google_user(&self, id: &str) -> u32 {
        self.file.borrow().integer(id, "google_user").ok().and_then(|n| n.try_into().ok()).unwrap_or(0)
    }
    pub fn set_google_user(&self, id: &str, user: u32) {
        self.change(|f| f.set_integer(id, "google_user", user as i32));
    }

    pub fn zoom(&self, site: &str) -> f64 {
        self.file.borrow().double(site, "zoom").ok().filter(|z| z.is_finite()).unwrap_or(1.0).clamp(0.5, 3.0)
    }
    pub fn set_zoom(&self, site: &str, zoom: f64) {
        self.change(|f| f.set_double(site, "zoom", zoom));
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn the_last_change_is_saved_before_quitting() {
        let folder = std::env::temp_dir().join(format!("denden-store-{}", std::process::id()));
        let path = folder.join("new/settings.ini");
        let store = Store::read(path.clone());
        for i in 0..200 {
            store.set_last_tab(&format!("tab-{i}"));
        }
        store.set_zoom("x", 1.3);
        store.finish();
        let saved = Store::read(path);
        assert_eq!(saved.last_tab().as_deref(), Some("tab-199"));
        assert_eq!(saved.zoom("x"), 1.3);
        fs::remove_dir_all(folder).unwrap();
    }
}

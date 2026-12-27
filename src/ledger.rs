//! The Token Ledger tab: a page built on this computer from the usage logs of
//! Claude Code and omp. Nothing runs until the tab is looked at.

use gtk4::{gdk, gio, glib};
use std::{
    cell::Cell,
    ffi::OsStr,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

/// An older page is rebuilt when the tab is opened.
const FRESH: Duration = Duration::from_secs(60 * 60);
/// Shared with the skill that publishes the same page to claude.ai.
const SCRIPT: &str = ".claude/skills/update-token-ledger-classic/scripts/build.sh";

#[derive(Default)]
pub struct Ledger {
    building: Cell<bool>,
    tried: Cell<Option<Instant>>,
}

fn folder() -> PathBuf {
    glib::user_cache_dir().join("token-ledger")
}

/// The tab's icon: data/token-ledger.svg at 48px, enough for 16 and 20px on sharp screens.
pub fn icon() -> Option<gdk::Texture> {
    gdk::Texture::from_bytes(&glib::Bytes::from_static(include_bytes!("../data/token-ledger.png"))).ok()
}

/// Without the build script there is nothing to show, so there is no tab either.
pub fn available() -> bool {
    glib::home_dir().join(SCRIPT).exists()
}

/// The last page that was built completely.
pub fn page() -> PathBuf {
    folder().join("page.html")
}

impl Ledger {
    pub fn is_building(&self) -> bool {
        self.building.get()
    }

    /// Whether the page is old. A build that just failed is not tried again at once.
    pub fn is_due(&self) -> bool {
        if self.tried.get().is_some_and(|t| t.elapsed() < FRESH) {
            return false;
        }
        let age = fs::metadata(page()).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        age.is_none_or(|age| age > FRESH)
    }

    /// Builds the page at low priority. The old one stays until the new one is done.
    pub async fn build(&self) -> Result<(), String> {
        self.building.set(true);
        self.tried.set(Some(Instant::now()));
        let result = build().await;
        self.building.set(false);
        result
    }
}

async fn build() -> Result<(), String> {
    let script = glib::home_dir().join(SCRIPT);
    if !script.exists() {
        return Err(format!("{} is missing.", script.display()));
    }
    let work = folder().join("work");
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;

    let launcher = gio::SubprocessLauncher::new(
        gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_PIPE,
    );
    launcher.setenv("GIT_TERMINAL_PROMPT", "0", true);
    let command: [&OsStr; 8] = [
        "nice".as_ref(), "-n19".as_ref(), "ionice".as_ref(), "-c3".as_ref(),
        "bash".as_ref(), script.as_ref(), work.as_ref(), "--page-only".as_ref(),
    ];
    let process = launcher.spawn(&command).map_err(|e| e.to_string())?;
    let (_, errors) = process.communicate_utf8_future(None).await.map_err(|e| e.to_string())?;
    if !process.is_successful() {
        let errors = errors.unwrap_or_default();
        let last = errors.lines().rev().find(|l| !l.trim().is_empty());
        return Err(last.unwrap_or("The build stopped without saying why.").into());
    }
    fs::rename(work.join("out/token-ledger-classic.html"), page()).map_err(|e| e.to_string())
}

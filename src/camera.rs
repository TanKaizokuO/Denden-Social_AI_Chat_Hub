//! Keeps pages from freezing when they ask which microphones there are.
//!
//! Before 2.55, WebKitGTK asks the desktop's camera portal every time a site
//! lists the devices or records, even for sound alone. It waits for the answer
//! in a loop without an end, so when none comes, the page is frozen and uses a
//! whole processor core until the app quits. WebKit skips the portal when
//! GStreamer has no PipeWire plugin, so the pages get a plugin folder without
//! that one. Microphones are found through PulseAudio as before. Cameras are left
//! to GStreamer's other plugins, which do not find every camera.

use std::{
    ffi::OsString,
    fs, io,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

const PORTAL_PLUGIN: &str = "libgstpipewire.so";

/// Has to run before anything starts a thread: it changes the environment,
/// which the page processes inherit.
pub fn avoid_portal() {
    let version = (webkit6::functions::major_version(), webkit6::functions::minor_version());
    let own_folders = ["GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PLUGIN_SYSTEM_PATH"].iter().any(|v| std::env::var_os(v).is_some());
    // In a Flatpak the portal is the only way to a camera.
    if version >= (2, 55) || own_folders || Path::new("/.flatpak-info").exists() {
        return;
    }
    let Some(system) = plugin_folder().filter(|f| f.join(PORTAL_PLUGIN).exists()) else { return };
    let ours = gtk4::glib::user_cache_dir().join("denden/gstreamer");
    let plugins = ours.join("plugins");
    if let Err(e) = link_plugins(&system, &plugins) {
        eprintln!("denden: pages may freeze when they look for microphones: {e}");
        return;
    }
    // SAFETY: called first thing in main, while this is the only thread.
    unsafe {
        std::env::set_var("GST_PLUGIN_SYSTEM_PATH_1_0", &plugins);
        // GStreamer's list of plugins. Other apps share the usual one, and
        // with another folder each would throw away what the other wrote.
        std::env::set_var("GST_REGISTRY", ours.join("registry.bin"));
    }
}

/// GStreamer keeps its plugins next to its library, which is loaded with WebKit.
fn plugin_folder() -> Option<PathBuf> {
    let maps = fs::read_to_string("/proc/self/maps").ok()?;
    let library = maps.lines().filter_map(|l| l.find('/').map(|at| &l[at..])).find(|p| p.contains("/libgstreamer-1.0.so"))?;
    Some(Path::new(library).parent()?.join("gstreamer-1.0"))
}

/// Makes `ours` hold a link to every plugin in `system` but the PipeWire one.
/// Links that are right stay untouched: the app may be running already.
fn link_plugins(system: &Path, ours: &Path) -> io::Result<()> {
    fs::create_dir_all(ours)?;
    let mut wanted: Vec<OsString> = Vec::new();
    for entry in fs::read_dir(system)? {
        let name = entry?.file_name();
        if name != PORTAL_PLUGIN && Path::new(&name).extension().is_some_and(|e| e == "so") {
            wanted.push(name);
        }
    }
    for entry in fs::read_dir(ours)? {
        let entry = entry?;
        let name = entry.file_name();
        if !wanted.contains(&name) || fs::read_link(entry.path()).ok() != Some(system.join(&name)) {
            fs::remove_file(entry.path())?;
        }
    }
    for name in wanted {
        match symlink(system.join(&name), ours.join(&name)) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn links_every_plugin_but_pipewire_and_follows_updates() {
        let root = std::env::temp_dir().join(format!("denden-camera-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (system, ours) = (root.join("system"), root.join("ours"));
        fs::create_dir_all(&system).unwrap();
        for name in ["libgstpulseaudio.so", "libgstvideo4linux2.so", PORTAL_PLUGIN, "notes.txt"] {
            fs::write(system.join(name), "").unwrap();
        }
        link_plugins(&system, &ours).unwrap();
        assert_eq!(names(&ours), ["libgstpulseaudio.so", "libgstvideo4linux2.so"]);

        // A plugin was removed, one added, and one link points elsewhere.
        fs::remove_file(system.join("libgstvideo4linux2.so")).unwrap();
        fs::write(system.join("libgstopus.so"), "").unwrap();
        fs::remove_file(ours.join("libgstpulseaudio.so")).unwrap();
        symlink("/nowhere", ours.join("libgstpulseaudio.so")).unwrap();
        link_plugins(&system, &ours).unwrap();
        assert_eq!(names(&ours), ["libgstopus.so", "libgstpulseaudio.so"]);
        assert_eq!(fs::read_link(ours.join("libgstpulseaudio.so")).unwrap(), system.join("libgstpulseaudio.so"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_the_plugins_of_the_loaded_gstreamer() {
        // The test program is linked with GStreamer only if it uses WebKit.
        assert!(webkit6::functions::major_version() >= 2);
        assert!(plugin_folder().unwrap().join("libgstcoreelements.so").exists());
    }
}

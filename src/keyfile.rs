//! The settings file on a Mac: the same format and names as GLib's `KeyFile`,
//! which Denden uses on Linux. Only what `store` needs.

use std::{cell::RefCell, collections::BTreeMap, fs, io, path::Path};

pub struct KeyFileFlags;

impl KeyFileFlags {
    pub const NONE: Self = Self;
}

#[derive(Debug)]
pub struct Missing;

#[derive(Default)]
pub struct KeyFile {
    groups: RefCell<BTreeMap<String, BTreeMap<String, String>>>,
}

impl KeyFile {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_from_file(&self, path: &Path, _: KeyFileFlags) -> io::Result<()> {
        self.read(&fs::read_to_string(path)?);
        Ok(())
    }

    /// Written next to the file first, so a crash cannot leave half of it.
    pub fn save_to_file(&self, path: &Path) -> io::Result<()> {
        let new = path.with_extension("new");
        fs::write(&new, self.text())?;
        fs::rename(new, path)
    }

    fn read(&self, text: &str) {
        let mut groups = self.groups.borrow_mut();
        let mut group = String::new();
        for line in text.lines().map(str::trim_start).filter(|l| !l.starts_with('#')) {
            if let Some(name) = line.trim_end().strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                group = name.into();
            } else if let Some((key, value)) = line.split_once('=') {
                groups.entry(group.clone()).or_default().insert(key.trim().into(), value.trim_start().into());
            }
        }
    }

    fn text(&self) -> String {
        let mut text = String::new();
        for (group, keys) in self.groups.borrow().iter().filter(|(_, keys)| !keys.is_empty()) {
            text += &format!("[{group}]\n");
            for (key, value) in keys {
                text += &format!("{key}={value}\n");
            }
            text.push('\n');
        }
        text
    }

    fn get(&self, group: &str, key: &str) -> Result<String, Missing> {
        self.groups.borrow().get(group).and_then(|g| g.get(key)).cloned().ok_or(Missing)
    }

    fn set(&self, group: &str, key: &str, value: String) {
        self.groups.borrow_mut().entry(group.into()).or_default().insert(key.into(), value);
    }

    pub fn string(&self, group: &str, key: &str) -> Result<String, Missing> {
        self.get(group, key).map(|v| unescape(&v))
    }
    pub fn boolean(&self, group: &str, key: &str) -> Result<bool, Missing> {
        self.get(group, key)?.trim().parse().map_err(|_| Missing)
    }
    pub fn integer(&self, group: &str, key: &str) -> Result<i32, Missing> {
        self.get(group, key)?.trim().parse().map_err(|_| Missing)
    }
    pub fn double(&self, group: &str, key: &str) -> Result<f64, Missing> {
        self.get(group, key)?.trim().parse().map_err(|_| Missing)
    }

    pub fn set_string(&self, group: &str, key: &str, value: &str) {
        self.set(group, key, escape(value));
    }
    pub fn set_boolean(&self, group: &str, key: &str, value: bool) {
        self.set(group, key, value.to_string());
    }
    pub fn set_integer(&self, group: &str, key: &str, value: i32) {
        self.set(group, key, value.to_string());
    }
    pub fn set_double(&self, group: &str, key: &str, value: f64) {
        self.set(group, key, value.to_string());
    }

    pub fn remove_group(&self, group: &str) -> Result<(), Missing> {
        self.groups.borrow_mut().remove(group).map(|_| ()).ok_or(Missing)
    }
}

fn escape(value: &str) -> String {
    let mut text = String::new();
    for c in value.chars() {
        match c {
            '\\' => text += "\\\\",
            '\n' => text += "\\n",
            '\r' => text += "\\r",
            '\t' => text += "\\t",
            ' ' if text.is_empty() => text += "\\s",
            c => text.push(c),
        }
    }
    text
}

fn unescape(value: &str) -> String {
    let mut text = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        text.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some('s') => ' ',
                Some(c) => c,
                None => '\\',
            },
            c => c,
        });
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_it_was_given() {
        let file = KeyFile::new();
        for name in ["Personal", " a = b ", "back\\slash\\n", "[x]", "# no", "é\n2", ""] {
            file.set_string("whatsapp", "name", name);
            let again = KeyFile::new();
            again.read(&file.text());
            assert_eq!(again.string("whatsapp", "name").unwrap(), name);
        }
        file.set_double("x", "zoom", 1.0);
        file.set_boolean("x", "open", false);
        let again = KeyFile::new();
        again.read(&file.text());
        assert_eq!(again.double("x", "zoom").unwrap(), 1.0);
        assert!(!again.boolean("x", "open").unwrap());
        assert!(again.integer("x", "missing").is_err());
        again.remove_group("x").unwrap();
        assert!(again.boolean("x", "open").is_err());
    }

    /// Both read and write the same files.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn agrees_with_glib() {
        use gtk4::glib;
        let theirs = glib::KeyFile::new();
        let ours = KeyFile::new();
        for (i, name) in ["Personal", " a = b ", "back\\slash\\n", "é\n2"].iter().enumerate() {
            theirs.set_string("a", &i.to_string(), name);
            ours.set_string("a", &i.to_string(), name);
        }
        theirs.set_boolean("b", "on", true);
        theirs.set_double("b", "zoom", 1.1);
        let read = KeyFile::new();
        read.read(&theirs.to_data());
        let back = glib::KeyFile::new();
        back.load_from_data(&ours.text(), glib::KeyFileFlags::NONE).unwrap();
        for (i, name) in ["Personal", " a = b ", "back\\slash\\n", "é\n2"].iter().enumerate() {
            assert_eq!(read.string("a", &i.to_string()).unwrap(), *name);
            assert_eq!(back.string("a", &i.to_string()).unwrap(), *name);
        }
        assert!(read.boolean("b", "on").unwrap());
        assert_eq!(read.double("b", "zoom").unwrap(), 1.1);
    }
}

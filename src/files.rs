//! Files on their way to a site: pasted ones and those picked in the file window.

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use std::{cell::RefCell, path::{Path, PathBuf}, rc::Rc};
use webkit6::{self as webkit, javascriptcore as jsc};

/// The script world and the message only `paste.js` can use.
const WORLD: &str = "denden";
const MESSAGE: &str = "paste";

/// Pasted files are copied through memory, so there has to be an end to it.
const MAX_PASTE: i64 = 100 * 1024 * 1024;

const IMAGES: [(&str, &str); 4] = [
    ("image/png", "image.png"),
    ("image/jpeg", "image.jpg"),
    ("image/webp", "image.webp"),
    ("image/gif", "image.gif"),
];

/// GTK's own size for the file window shows six rows.
const PICKER_SIZE: (i32, i32) = (960, 640);

/// A Flatpak sees the Downloads folder and what the user picks, nothing else.
fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

// ---- Pasting -------------------------------------------------------------------

/// Makes pasting images and copied files work. `failed` gets a text for the user.
pub fn allow_paste(scripts: &webkit::UserContentManager, failed: impl Fn(&str) + 'static) {
    let failed = Rc::new(failed);
    scripts.connect_script_message_with_reply_received(Some(MESSAGE), move |_, message, reply| {
        let Some(context) = message.context() else { return false };
        let (reply, failed) = (reply.clone(), failed.clone());
        glib::spawn_future_local(async move {
            let (text, files) = clipboard_files().await.unwrap_or_else(|e| {
                failed(&format!("Could not paste: {}", e.message()));
                Default::default()
            });
            let flat: Vec<&str> = std::iter::once(&text).chain(files.iter().flatten()).map(String::as_str).collect();
            reply.return_value(&jsc::Value::new_array_from_strv(&context, &flat));
        });
        true
    });
    scripts.register_script_message_handler_with_reply(MESSAGE, Some(WORLD));
    scripts.add_script(&webkit::UserScript::for_world(
        include_str!("paste.js"),
        webkit::UserContentInjectedFrames::AllFrames,
        webkit::UserScriptInjectionTime::Start,
        WORLD,
        &[],
        &[],
    ));
}

/// Name, type and base64 contents of a file.
type Packed = [String; 3];

/// The files or the image on the clipboard. WebKit hides the text that office
/// programs put next to an image, so that comes along too.
async fn clipboard_files() -> Result<(String, Vec<Packed>), glib::Error> {
    let Some(clipboard) = gdk::Display::default().map(|d| d.clipboard()) else { return Ok(Default::default()) };
    let formats = clipboard.formats();

    // Only files copied in another app: a site could put the path of a private
    // file on the clipboard and wait for the user to paste it.
    if formats.contain_mime_type("text/uri-list") && !clipboard.is_local() {
        let list = clipboard.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await?;
        let files = list.get::<gdk::FileList>().map(|l| l.files()).unwrap_or_default();
        return Ok((String::new(), read_files(&files).await?));
    }

    if !IMAGES.iter().any(|(mime, _)| formats.contain_mime_type(mime)) {
        return Ok(Default::default());
    }
    let text = if formats.contain_mime_type("text/plain") || formats.contain_mime_type("text/plain;charset=utf-8") {
        clipboard.read_text_future().await?.unwrap_or_default().into()
    } else {
        String::new()
    };
    let (stream, mime) = clipboard.read_future(&IMAGES.map(|(mime, _)| mime), glib::Priority::DEFAULT).await?;
    let memory = gio::MemoryOutputStream::new_resizable();
    let flags = gio::OutputStreamSpliceFlags::CLOSE_SOURCE | gio::OutputStreamSpliceFlags::CLOSE_TARGET;
    memory.splice_future(&stream, flags, glib::Priority::DEFAULT).await?;
    let name = IMAGES.iter().find(|(m, _)| *m == mime).map_or("image", |(_, name)| name);
    let image = [name.into(), mime.into(), glib::base64_encode(&memory.steal_as_bytes()).into()];
    Ok((text, vec![image]))
}

async fn read_files(files: &[gio::File]) -> Result<Vec<Packed>, glib::Error> {
    let mut found = Vec::new();
    let mut total = 0;
    for file in files {
        let wanted = "standard::type,standard::size,standard::content-type,standard::display-name";
        let info = match file.query_info_future(wanted, gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await {
            Err(e) if in_flatpak() && e.matches(gio::IOErrorEnum::NotFound) => {
                let text = "Denden cannot see that file's folder. Use the site's attach button.";
                return Err(glib::Error::new(gio::IOErrorEnum::NotFound, text));
            }
            info => info?,
        };
        if info.file_type() != gio::FileType::Regular {
            continue;
        }
        total += info.size();
        if total > MAX_PASTE {
            let text = "over 100 MB. Use the site's attach button.";
            return Err(glib::Error::new(gio::IOErrorEnum::MessageTooLarge, text));
        }
        let mime = info.content_type().and_then(|t| gio::content_type_get_mime_type(&t)).unwrap_or_default();
        found.push((file, info.display_name(), mime));
    }
    let mut read = Vec::new();
    for (file, name, mime) in found {
        let (bytes, _) = file.load_contents_future().await?;
        read.push([name.into(), mime.into(), glib::base64_encode(&bytes).into()]);
    }
    Ok(read)
}

// ---- Picking -------------------------------------------------------------------

/// The folder the last file came from, until the app quits.
#[derive(Default)]
pub struct Picker {
    folder: Rc<RefCell<Option<PathBuf>>>,
}

impl Picker {
    /// WebKit's own file window is tiny and opens on "Recent". Returns false to
    /// leave it to WebKit: in a Flatpak only the system's window sees the user's files.
    #[allow(deprecated)] // the newer gtk::FileDialog cannot be given a size
    pub fn run(&self, parent: Option<&gtk::Window>, request: &webkit::FileChooserRequest) -> bool {
        if in_flatpak() {
            return false;
        }
        let many = request.selects_multiple();
        let dialog = gtk::FileChooserDialog::builder()
            .title(if many { "Select files" } else { "Select a file" })
            .action(gtk::FileChooserAction::Open)
            .select_multiple(many)
            .use_header_bar(1)
            .modal(true)
            .destroy_with_parent(true)
            .build();
        dialog.add_css_class("hub-files"); // see style.css
        dialog.set_transient_for(parent);
        dialog.add_button("Cancel", gtk::ResponseType::Cancel);
        dialog.add_button("Open", gtk::ResponseType::Accept);
        dialog.set_default_response(gtk::ResponseType::Accept);
        if let Some(filter) = request.mime_types_filter() {
            dialog.set_filter(&filter);
        }

        let last = self.folder.borrow().clone().filter(|f| f.is_dir());
        let folder = last.unwrap_or_else(|| start_folder(&request.mime_types()));
        if let Err(e) = dialog.set_current_folder(Some(&gio::File::for_path(folder))) {
            eprintln!("denden: {e}");
        }

        let (request, folder) = (request.clone(), self.folder.clone());
        dialog.connect_response(move |dialog, response| {
            let paths: Vec<PathBuf> = if response == gtk::ResponseType::Accept {
                dialog.files().iter::<gio::File>().flatten().filter_map(|f| f.path()).collect()
            } else {
                Vec::new()
            };
            let names: Vec<&str> = paths.iter().filter_map(|p| p.to_str()).collect();
            if names.is_empty() {
                request.cancel();
            } else {
                request.select_files(&names);
                folder.replace(paths[0].parent().map(Into::into));
            }
            dialog.destroy();
        });

        // GTK sets the size it saved last while it realizes the window.
        WidgetExt::realize(&dialog);
        let (width, height) = dialog.default_size();
        dialog.set_default_size(width.max(PICKER_SIZE.0), height.max(PICKER_SIZE.1));
        dialog.present();
        true
    }
}

fn start_folder(types: &[glib::GString]) -> PathBuf {
    let media = !types.is_empty() && types.iter().all(|t| t.starts_with("image/") || t.starts_with("video/"));
    let folder = if media { glib::UserDirectory::Pictures } else { glib::UserDirectory::Downloads };
    glib::user_special_dir(folder).filter(|f| f.is_dir()).unwrap_or_else(glib::home_dir)
}

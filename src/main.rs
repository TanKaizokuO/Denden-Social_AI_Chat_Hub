mod hub;
mod sites;
mod store;
mod theme;

use gtk4::{self as gtk, gio, glib, prelude::*};
use std::{cell::RefCell, rc::Rc};

pub const APP_ID: &str = "io.github.TanKaizokuO.SocialHub";

fn main() -> glib::ExitCode {
    glib::set_application_name("Social Hub");
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    // Starting the app a second time lands here too, in the first process.
    let hub: Rc<RefCell<Option<Rc<hub::Hub>>>> = Rc::default();
    app.connect_command_line(move |app, cmd| {
        let wanted = match cmd.arguments().get(1).map(|a| a.to_string_lossy().into_owned()) {
            None => None,
            Some(id) => match sites::index_of(&id) {
                Some(i) => Some(i),
                None => {
                    let ids: Vec<_> = sites::SITES.iter().map(|s| s.id).collect();
                    eprintln!("usage: social-hub [{}]", ids.join("|"));
                    return glib::ExitCode::FAILURE;
                }
            },
        };
        let hub = hub.borrow_mut().get_or_insert_with(|| hub::Hub::new(app, wanted)).clone();
        if let Some(i) = wanted {
            hub.show(i);
        }
        hub.present();
        glib::ExitCode::SUCCESS
    });
    app.run()
}

mod accounts;
#[cfg(any(test, target_os = "macos"))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod keyfile;
mod sites;
mod store;

#[cfg(target_os = "macos")]
mod mac;

#[cfg(not(target_os = "macos"))]
mod camera;
#[cfg(not(target_os = "macos"))]
mod files;
#[cfg(not(target_os = "macos"))]
mod hub;
#[cfg(not(target_os = "macos"))]
mod ledger;
#[cfg(not(target_os = "macos"))]
mod setup;
#[cfg(not(target_os = "macos"))]
mod theme;

pub const APP_ID: &str = "io.github.TanKaizokuO.Denden";

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(not(target_os = "macos"))]
fn main() -> gtk4::glib::ExitCode {
    use gtk4::{self as gtk, gio, glib, prelude::*};
    use std::{cell::RefCell, rc::Rc};

    camera::avoid_portal();
    glib::set_application_name("Denden");
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    // Starting the app a second time lands here too, in the first process.
    let hub: Rc<RefCell<Option<Rc<hub::Hub>>>> = Rc::default();
    app.connect_command_line(move |app, cmd| {
        let wanted = cmd.arguments().get(1).map(|a| a.to_string_lossy().to_lowercase());
        if wanted.as_deref().is_some_and(|id| accounts::site_of(id).is_none()) {
            let ids: Vec<_> = sites::SITES.iter().map(|s| s.id).collect();
            eprintln!("usage: denden [{}]", ids.join("|"));
            return glib::ExitCode::FAILURE;
        }
        let hub = hub.borrow_mut().get_or_insert_with(|| hub::Hub::new(app, wanted.clone())).clone();
        if let Some(id) = wanted {
            hub.show_id(&id);
        }
        hub.present();
        glib::ExitCode::SUCCESS
    });
    let code = app.run();
    hub::delete_removed(&store::Store::open());
    code
}

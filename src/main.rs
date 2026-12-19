// SPDX-License-Identifier: GPL-3.0-or-later

mod backend;
mod compress;
mod files;
mod i18n;
mod merge;
mod ranges;
mod rotate;
mod split;
mod task;
mod widgets;
mod window;

use adw::prelude::*;
use gtk::glib;

const APP_ID: &str = "io.github.xdanep.Archivista";
const APP_NAME: &str = "Archivista";

fn main() -> glib::ExitCode {
    i18n::init();
    gtk::gio::resources_register_include!("archivista.gresource")
        .expect("the embedded resources are valid");
    glib::set_application_name(APP_NAME);

    let app = adw::Application::builder().application_id(APP_ID).build();

    app.connect_startup(|_| i18n::use_bundled_libraries());
    app.connect_activate(|app| {
        // Launching the app again focuses the existing window.
        let window = app
            .active_window()
            .unwrap_or_else(|| window::build(app).upcast());
        window.present();
    });
    app.set_accels_for_action("win.open", &["<Control>o"]);
    app.set_accels_for_action("window.close", &["<Control>w", "<Control>q"]);

    app.run()
}

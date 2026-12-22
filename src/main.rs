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
mod workspace;

use adw::prelude::*;
use gtk::{gio, glib};

const APP_ID: &str = "io.github.xdanep.Archivista";
const APP_NAME: &str = "Archivista";

fn main() -> glib::ExitCode {
    i18n::init();
    gio::resources_register_include!("archivista.gresource")
        .expect("the embedded resources are valid");
    glib::set_application_name(APP_NAME);

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_startup(|_| i18n::use_bundled_libraries());
    app.connect_activate(|app| main_window(app).present());
    app.connect_open(|app, files, _| {
        let window = main_window(app);
        window::open(&window, files);
        window.present();
    });
    app.set_accels_for_action("win.open", &["<Control>o"]);
    app.set_accels_for_action("window.close", &["<Control>w", "<Control>q"]);

    app.run()
}

/// Launching the app again uses the existing window.
fn main_window(app: &adw::Application) -> adw::ApplicationWindow {
    app.windows()
        .into_iter()
        .find_map(|window| window.downcast().ok())
        .unwrap_or_else(|| window::build(app))
}

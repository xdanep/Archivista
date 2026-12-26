// SPDX-License-Identifier: GPL-3.0-or-later

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::i18n::{gettext, gettext_f};
use crate::{APP_ID, APP_NAME, files, workspace::Workspace};

/// The workspace that was shown last, which may have been closed since.
type Current = Rc<RefCell<Option<Workspace>>>;

pub fn build(app: &adw::Application) -> adw::ApplicationWindow {
    let navigation = adw::NavigationView::new();
    navigation.add(&welcome_page());

    let toasts = adw::ToastOverlay::new();
    toasts.add_css_class("drop-area");
    toasts.set_child(Some(&navigation));

    let drop_hint = drop_hint();
    drop_hint.connect_reveal_child_notify(glib::clone!(
        #[weak]
        toasts,
        move |hint| {
            if hint.reveals_child() {
                toasts.add_css_class("blurred");
            } else {
                toasts.remove_css_class("blurred");
            }
        }
    ));
    let content = gtk::Overlay::builder().child(&toasts).build();
    content.add_overlay(&drop_hint);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(700)
        .default_height(600)
        .width_request(360)
        .height_request(300)
        .content(&content)
        .build();

    let current = Current::default();
    let add = Rc::new(glib::clone!(
        #[weak]
        navigation,
        #[weak]
        toasts,
        move |chosen: &[gio::File]| add_files(&navigation, &toasts, &current, chosen)
    ));

    let open = gio::ActionEntry::builder("open")
        .activate(glib::clone!(
            #[weak]
            toasts,
            #[strong]
            add,
            move |window: &adw::ApplicationWindow, _, _| {
                let window = window.clone();
                let add = add.clone();
                glib::spawn_future_local(async move {
                    let chosen = files::open(Some(window.upcast_ref()), &toasts).await;
                    add(&chosen);
                });
            }
        ))
        .build();
    // Used by `open`, with the URIs of the files.
    let add_uris = gio::ActionEntry::builder("add-uris")
        .parameter_type(Some(&Vec::<String>::static_variant_type()))
        .activate(glib::clone!(
            #[strong]
            add,
            move |_: &adw::ApplicationWindow, _, uris| {
                let uris: Vec<String> = uris.and_then(|uris| uris.get()).unwrap_or_default();
                let chosen: Vec<gio::File> =
                    uris.iter().map(|uri| gio::File::for_uri(uri)).collect();
                add(&chosen);
            }
        ))
        .build();
    let about = gio::ActionEntry::builder("about")
        .activate(|window: &adw::ApplicationWindow, _, _| about_dialog().present(Some(window)))
        .build();
    window.add_action_entries([open, add_uris, about]);

    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    // Before the text entries, which would take the files as text.
    drop.set_propagation_phase(gtk::PropagationPhase::Capture);
    drop.bind_property("current-drop", &drop_hint, "reveal-child")
        .transform_to(|_, drop: Option<gdk::Drop>| Some(drop.is_some()))
        .build();
    drop.connect_drop(move |_, value, _, _| match value.get::<gdk::FileList>() {
        Ok(list) => {
            add(&list.files());
            true
        }
        Err(_) => false,
    });
    content.add_controller(drop);

    window
}

/// Adds files that come from outside, such as the file manager.
pub fn open(window: &adw::ApplicationWindow, files: &[gio::File]) {
    let uris: Vec<String> = files.iter().map(|file| file.uri().into()).collect();
    if let Err(error) = WidgetExt::activate_action(window, "win.add-uris", Some(&uris.to_variant()))
    {
        eprintln!("Could not open the files: {error}");
    }
}

/// Adds the files to the open workspace, or opens one with them.
fn add_files(
    navigation: &adw::NavigationView,
    toasts: &adw::ToastOverlay,
    current: &Current,
    chosen: &[gio::File],
) {
    let paths = files::local_pdfs(chosen, toasts);
    if paths.is_empty() {
        return;
    }

    let open = current
        .borrow()
        .clone()
        .filter(|workspace| workspace.is_open_in(navigation));
    match open {
        Some(workspace) => workspace.add(&paths),
        None => {
            let workspace = Workspace::new(toasts, &paths);
            navigation.pop_to_tag("welcome");
            navigation.push(&workspace.page);
            current.replace(Some(workspace));
        }
    }
}

/// The primary menu of the pages after the welcome one.
pub fn main_menu() -> gtk::MenuButton {
    let menu = gio::Menu::new();
    menu.append(
        Some(&gettext_f("_About {app}", &[("app", APP_NAME)])),
        Some("win.about"),
    );
    gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text(gettext("Main Menu"))
        .menu_model(&menu)
        .primary(true)
        .build()
}

fn welcome_page() -> adw::NavigationPage {
    let button = gtk::Button::builder()
        .label(gettext("_Open Files…"))
        .use_underline(true)
        .action_name("win.open")
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();

    let content = adw::StatusPage::builder()
        .icon_name(APP_ID)
        .title(APP_NAME)
        .description(gettext("Drag and drop PDF files here"))
        .child(&button)
        .build();

    let about = gtk::Button::builder()
        .icon_name("help-about-symbolic")
        .tooltip_text(gettext_f("About {app}", &[("app", APP_NAME)]))
        .action_name("win.about")
        .build();

    let header = adw::HeaderBar::builder().show_title(false).build();
    header.pack_start(&about);

    let page = page(APP_NAME, &header, &content);
    page.set_tag(Some("welcome"));
    page
}

/// Covers the window while files are dragged over it.
fn drop_hint() -> gtk::Revealer {
    let hint = adw::StatusPage::builder()
        .icon_name("document-open-symbolic")
        .title(gettext("Drop PDF Files Here"))
        .css_classes(["drop-hint"])
        .build();
    // The files are dropped on what is below.
    gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .can_target(false)
        .child(&hint)
        .build()
}

fn page(
    title: &str,
    header: &adw::HeaderBar,
    content: &impl IsA<gtk::Widget>,
) -> adw::NavigationPage {
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(header);
    toolbar.set_content(Some(content));

    adw::NavigationPage::new(&toolbar, title)
}

fn about_dialog() -> adw::AboutDialog {
    let dialog = adw::AboutDialog::builder()
        .application_name(APP_NAME)
        .application_icon(APP_ID)
        .developer_name("Aniel Castañeda Borrego")
        .developers(["Aniel Castañeda Borrego https://github.com/xdanep"])
        .copyright("© 2026 Aniel Castañeda Borrego")
        .version(env!("CARGO_PKG_VERSION"))
        .website(env!("CARGO_PKG_REPOSITORY"))
        .license_type(gtk::License::Gpl30)
        .build();
    // Translators: write your name here, and optionally your website or email.
    let credits = gettext("translator-credits");
    if credits != "translator-credits" {
        dialog.set_translator_credits(&credits);
    }
    dialog.add_acknowledgement_section(
        Some(&gettext("Based on")),
        &["Qpdf Tools by Silas Henrique https://github.com/silash35/qpdftools"],
    );
    dialog
}

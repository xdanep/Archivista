// SPDX-License-Identifier: GPL-3.0-or-later

use std::{path::PathBuf, rc::Rc};

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::i18n::{gettext, gettext_f, gettext_noop, ngettext_f};
use crate::{APP_ID, APP_NAME, compress, files, merge, rotate, split};

enum ToolKind {
    Compress,
    Split,
    Merge,
    Rotate,
}

struct Tool {
    kind: ToolKind,
    title: &'static str,
    description: &'static str,
    icon: &'static str,
    /// Whether the tool can work on several files at once.
    multiple: bool,
}

const TOOLS: [Tool; 4] = [
    Tool {
        kind: ToolKind::Compress,
        title: gettext_noop("Compress"),
        description: gettext_noop("Reduce the size of a PDF file"),
        icon: "package-x-generic-symbolic",
        multiple: false,
    },
    Tool {
        kind: ToolKind::Split,
        title: gettext_noop("Split"),
        description: gettext_noop("Extract pages or divide a PDF into several"),
        icon: "edit-cut-symbolic",
        multiple: false,
    },
    Tool {
        kind: ToolKind::Merge,
        title: gettext_noop("Merge"),
        description: gettext_noop("Join several PDF files into one"),
        icon: "list-add-symbolic",
        multiple: true,
    },
    Tool {
        kind: ToolKind::Rotate,
        title: gettext_noop("Rotate"),
        description: gettext_noop("Turn the pages of a PDF file"),
        icon: "object-rotate-right-symbolic",
        multiple: false,
    },
];

pub fn build(app: &adw::Application) -> adw::ApplicationWindow {
    let navigation = adw::NavigationView::new();
    navigation.add(&welcome_page());

    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&navigation));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(700)
        .default_height(600)
        .width_request(360)
        .height_request(300)
        .content(&toasts)
        .build();

    let open = gio::ActionEntry::builder("open")
        .activate(glib::clone!(
            #[weak]
            navigation,
            #[weak]
            toasts,
            move |window: &adw::ApplicationWindow, _, _| {
                let window = window.clone();
                glib::spawn_future_local(async move {
                    let chosen = files::open(Some(window.upcast_ref()), &toasts).await;
                    show_tools(&navigation, &toasts, &chosen);
                });
            }
        ))
        .build();
    let about = gio::ActionEntry::builder("about")
        .activate(|window: &adw::ApplicationWindow, _, _| about_dialog().present(Some(window)))
        .build();
    window.add_action_entries([open, about]);

    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    drop.connect_drop(glib::clone!(
        #[weak]
        navigation,
        #[weak]
        toasts,
        #[upgrade_or]
        false,
        move |_, value, _, _| match value.get::<gdk::FileList>() {
            Ok(list) => {
                show_tools(&navigation, &toasts, &list.files());
                true
            }
            Err(_) => false,
        }
    ));
    toasts.add_controller(drop);

    window
}

/// Shows the tools for files that come from outside, such as the file manager.
pub fn open(window: &adw::ApplicationWindow, files: &[gio::File]) {
    let toasts = window.content().and_downcast::<adw::ToastOverlay>();
    let navigation = toasts
        .as_ref()
        .and_then(|toasts| toasts.child())
        .and_downcast::<adw::NavigationView>();
    if let (Some(navigation), Some(toasts)) = (navigation, toasts) {
        show_tools(&navigation, &toasts, files);
    }
}

/// Shows the tools for the given files, replacing any previous selection.
fn show_tools(navigation: &adw::NavigationView, toasts: &adw::ToastOverlay, files: &[gio::File]) {
    // A page that cannot be left has a running task.
    if navigation
        .visible_page()
        .is_some_and(|page| !page.can_pop())
    {
        toasts.add_toast(adw::Toast::new(&gettext(
            "Wait for the current task to finish",
        )));
        return;
    }

    let paths = files::local_pdfs(files, toasts);
    if !paths.is_empty() {
        navigation.pop_to_tag("welcome");
        navigation.push(&tools_page(navigation, toasts, paths));
    }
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

fn tools_page(
    navigation: &adw::NavigationView,
    toasts: &adw::ToastOverlay,
    paths: Vec<PathBuf>,
) -> adw::NavigationPage {
    let names: Vec<String> = paths.iter().map(|path| files::name(path)).collect();

    // File names are plain text, not markup.
    let selection = adw::ActionRow::builder()
        .use_markup(false)
        .subtitle_lines(3)
        .build();
    if let [name] = names.as_slice() {
        selection.set_title(name);
    } else {
        selection.set_title(&ngettext_f(
            "{count} file",
            "{count} files",
            names.len() as u32,
            &[],
        ));
        selection.set_subtitle(&names.join(", "));
    }
    selection.add_prefix(&gtk::Image::from_icon_name("x-office-document-symbolic"));
    let selection_group = adw::PreferencesGroup::new();
    selection_group.add(&selection);

    let tools_group = adw::PreferencesGroup::builder()
        .title(gettext("What do you want to do?"))
        .build();
    let paths: Rc<[PathBuf]> = paths.into();
    for tool in &TOOLS {
        let available = paths.len() == 1 || tool.multiple;
        let row = adw::ActionRow::builder()
            .title(gettext(tool.title))
            .subtitle(if available {
                gettext(tool.description)
            } else {
                gettext("Only available for a single file")
            })
            .activatable(true)
            .sensitive(available)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name(tool.icon));
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        row.connect_activated(glib::clone!(
            #[weak]
            navigation,
            #[weak]
            toasts,
            #[strong]
            paths,
            move |_| {
                let page = match tool.kind {
                    ToolKind::Compress => compress::page(paths[0].clone(), &toasts),
                    ToolKind::Merge => merge::page(&paths, &toasts),
                    ToolKind::Split => split::page(paths[0].clone(), &toasts),
                    ToolKind::Rotate => rotate::page(paths[0].clone(), &toasts),
                };
                navigation.push(&page);
            }
        ));
        tools_group.add(&row);
    }

    let content = adw::PreferencesPage::new();
    content.add(&selection_group);
    content.add(&tools_group);

    page(&gettext("Tools"), &adw::HeaderBar::new(), &content)
}

pub fn page(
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

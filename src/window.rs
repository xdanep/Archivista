// SPDX-License-Identifier: GPL-3.0-or-later

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::{APP_ID, APP_NAME, compress};

#[derive(Clone, Copy, PartialEq)]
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
        title: "Compress",
        description: "Reduce the size of a PDF file",
        icon: "package-x-generic-symbolic",
        multiple: false,
    },
    Tool {
        kind: ToolKind::Split,
        title: "Split",
        description: "Extract a page range or every page",
        icon: "edit-cut-symbolic",
        multiple: false,
    },
    Tool {
        kind: ToolKind::Merge,
        title: "Merge",
        description: "Join several PDF files into one",
        icon: "list-add-symbolic",
        multiple: true,
    },
    Tool {
        kind: ToolKind::Rotate,
        title: "Rotate",
        description: "Turn the pages of a PDF file",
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
            move |window: &adw::ApplicationWindow, _, _| choose_files(window, &navigation, &toasts)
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
                show_tools(&navigation, &toasts, list.files());
                true
            }
            Err(_) => false,
        }
    ));
    toasts.add_controller(drop);

    window
}

fn choose_files(
    window: &adw::ApplicationWindow,
    navigation: &adw::NavigationView,
    toasts: &adw::ToastOverlay,
) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("PDF files"));
    filter.add_mime_type("application/pdf");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);

    let dialog = gtk::FileDialog::builder()
        .title("Open Files")
        .filters(&filters)
        .build();

    dialog.open_multiple(
        Some(window),
        gio::Cancellable::NONE,
        glib::clone!(
            #[weak]
            navigation,
            #[weak]
            toasts,
            move |result| match result {
                Ok(list) => {
                    let files = list.iter::<gio::File>().flatten().collect();
                    show_tools(&navigation, &toasts, files);
                }
                Err(error) if error.matches(gtk::DialogError::Dismissed) => {}
                Err(error) => {
                    eprintln!("Could not open the file chooser: {error}");
                    toasts.add_toast(adw::Toast::new("Could not open the file chooser"));
                }
            }
        ),
    );
}

/// Shows the tools for the given files, replacing any previous selection.
fn show_tools(
    navigation: &adw::NavigationView,
    toasts: &adw::ToastOverlay,
    mut files: Vec<gio::File>,
) {
    // A page that cannot be left has a running task.
    if navigation
        .visible_page()
        .is_some_and(|page| !page.can_pop())
    {
        toasts.add_toast(adw::Toast::new("Wait for the current task to finish"));
        return;
    }

    let total = files.len();
    files.retain(is_local_pdf);

    if files.len() < total {
        toasts.add_toast(adw::Toast::new("Only local PDF files can be opened"));
    }
    if !files.is_empty() {
        navigation.pop_to_tag("welcome");
        navigation.push(&tools_page(navigation, toasts, &files));
    }
}

/// Cheap check by file name; qpdf validates the contents later.
fn is_local_pdf(file: &gio::File) -> bool {
    file.path().is_some_and(|path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    })
}

fn welcome_page() -> adw::NavigationPage {
    let button = gtk::Button::builder()
        .label("_Open Files…")
        .use_underline(true)
        .action_name("win.open")
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();

    let content = adw::StatusPage::builder()
        .icon_name(APP_ID)
        .title(APP_NAME)
        .description("Drag and drop PDF files here")
        .child(&button)
        .build();

    let menu = gio::Menu::new();
    menu.append(Some(&format!("_About {APP_NAME}")), Some("win.about"));
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main Menu")
        .menu_model(&menu)
        .primary(true)
        .build();

    let header = adw::HeaderBar::builder().show_title(false).build();
    header.pack_end(&menu_button);

    let page = page(APP_NAME, &header, &content);
    page.set_tag(Some("welcome"));
    page
}

fn tools_page(
    navigation: &adw::NavigationView,
    toasts: &adw::ToastOverlay,
    files: &[gio::File],
) -> adw::NavigationPage {
    let names: Vec<String> = files
        .iter()
        .filter_map(|file| file.basename())
        .map(|name| name.display().to_string())
        .collect();

    // File names are plain text, not markup.
    let selection = adw::ActionRow::builder()
        .use_markup(false)
        .subtitle_lines(3)
        .build();
    if let [name] = names.as_slice() {
        selection.set_title(name);
    } else {
        selection.set_title(&format!("{} files", names.len()));
        selection.set_subtitle(&names.join(", "));
    }
    selection.add_prefix(&gtk::Image::from_icon_name("x-office-document-symbolic"));
    let selection_group = adw::PreferencesGroup::new();
    selection_group.add(&selection);

    let tools_group = adw::PreferencesGroup::builder()
        .title("What do you want to do?")
        .build();
    let path = files.first().and_then(|file| file.path());
    for tool in &TOOLS {
        let available = files.len() == 1 || tool.multiple;
        let row = adw::ActionRow::builder()
            .title(tool.title)
            .subtitle(if available {
                tool.description
            } else {
                "Only available for a single file"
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
            path,
            move |_| {
                let page = match (tool.kind, &path) {
                    (ToolKind::Compress, Some(path)) => compress::page(path.clone(), &toasts),
                    _ => tool_page(tool),
                };
                navigation.push(&page);
            }
        ));
        tools_group.add(&row);
    }

    let content = adw::PreferencesPage::new();
    content.add(&selection_group);
    content.add(&tools_group);

    page("Tools", &adw::HeaderBar::new(), &content)
}

/// Placeholder until each tool gets its own page.
fn tool_page(tool: &Tool) -> adw::NavigationPage {
    let content = adw::StatusPage::builder()
        .icon_name(tool.icon)
        .title(tool.title)
        .description("This tool is not available yet")
        .build();

    page(tool.title, &adw::HeaderBar::new(), &content)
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
        .developer_name("xdanep")
        .version(env!("CARGO_PKG_VERSION"))
        .website(env!("CARGO_PKG_REPOSITORY"))
        .license_type(gtk::License::Gpl30)
        .build();
    dialog.add_acknowledgement_section(
        Some("Based on"),
        &["Qpdf Tools by Silas Henrique https://github.com/silash35/qpdftools"],
    );
    dialog
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_local_pdfs() {
        assert!(is_local_pdf(&gio::File::for_path("/tmp/a.pdf")));
        assert!(is_local_pdf(&gio::File::for_path("/tmp/A & B.PDF")));
        assert!(!is_local_pdf(&gio::File::for_path("/tmp/a.png")));
        assert!(!is_local_pdf(&gio::File::for_path("/tmp/pdf")));
        assert!(!is_local_pdf(&gio::File::for_uri(
            "https://example.com/a.pdf"
        )));
    }
}

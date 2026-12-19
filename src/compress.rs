// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};

use crate::{
    backend::{self, Error, Quality, Sizes},
    window,
};

const QUALITIES: [(Quality, &str, &str); 4] = [
    (Quality::Screen, "Smallest", "72 dpi images, for screens"),
    (
        Quality::Ebook,
        "Balanced",
        "150 dpi images, for reading and sharing",
    ),
    (Quality::Printer, "High", "300 dpi images, for printing"),
    (
        Quality::Prepress,
        "Maximum",
        "300 dpi images and original colors, for professional printing",
    ),
];

type Task = Rc<RefCell<Option<glib::JoinHandle<()>>>>;

pub fn page(input: PathBuf, toasts: &adw::ToastOverlay) -> adw::NavigationPage {
    let quality = Rc::new(Cell::new(Quality::Ebook));
    let task = Task::default();

    let button = gtk::Button::builder()
        .label("_Compress…")
        .use_underline(true)
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    let cancel = gtk::Button::builder()
        .label("_Cancel")
        .use_underline(true)
        .halign(gtk::Align::Center)
        .css_classes(["pill"])
        .build();

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .build();
    stack.add_named(&options(&quality, &button), Some("options"));
    stack.add_named(&progress(&cancel), Some("progress"));

    let page = window::page("Compress", &adw::HeaderBar::new(), &stack);

    button.connect_clicked(glib::clone!(
        #[weak]
        page,
        #[weak]
        stack,
        #[weak]
        toasts,
        #[strong]
        task,
        move |_| {
            let future = glib::clone!(
                #[weak]
                page,
                #[weak]
                stack,
                #[weak]
                toasts,
                #[strong]
                input,
                #[strong]
                quality,
                async move {
                    let Some(output) = choose_output(&page, &toasts, &input).await else {
                        return;
                    };
                    set_busy(&page, &stack, true);
                    let result = backend::compress(&input, &output, quality.get()).await;
                    set_busy(&page, &stack, false);
                    show_result(&page, &toasts, &output, result);
                }
            );
            task.replace(Some(glib::spawn_future_local(future)));
        }
    ));
    cancel.connect_clicked(glib::clone!(
        #[weak]
        page,
        #[weak]
        stack,
        #[strong]
        task,
        move |_| {
            abort(&task);
            set_busy(&page, &stack, false);
        }
    ));
    // Closing the window must not leave Ghostscript running.
    stack.connect_unrealize(move |_| abort(&task));

    page
}

fn abort(task: &Task) {
    if let Some(task) = task.take() {
        task.abort();
    }
}

fn set_busy(page: &adw::NavigationPage, stack: &gtk::Stack, busy: bool) {
    page.set_can_pop(!busy);
    stack.set_visible_child_name(if busy { "progress" } else { "options" });
}

fn options(quality: &Rc<Cell<Quality>>, button: &gtk::Button) -> adw::PreferencesPage {
    let group = adw::PreferencesGroup::builder().title("Quality").build();

    let mut first: Option<gtk::CheckButton> = None;
    for (value, title, subtitle) in QUALITIES {
        let check = gtk::CheckButton::builder()
            .active(value == quality.get())
            .valign(gtk::Align::Center)
            .build();
        check.set_group(first.as_ref());
        check.connect_toggled(glib::clone!(
            #[strong]
            quality,
            move |check| {
                if check.is_active() {
                    quality.set(value);
                }
            }
        ));

        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(subtitle)
            .activatable_widget(&check)
            .build();
        row.add_prefix(&check);
        group.add(&row);
        first.get_or_insert(check);
    }

    let button_group = adw::PreferencesGroup::new();
    button_group.add(button);

    let content = adw::PreferencesPage::new();
    content.add(&group);
    content.add(&button_group);
    content
}

fn progress(cancel: &gtk::Button) -> adw::StatusPage {
    let spinner = gtk::Spinner::builder()
        .spinning(true)
        .width_request(48)
        .height_request(48)
        .halign(gtk::Align::Center)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 36);
    content.append(&spinner);
    content.append(cancel);

    adw::StatusPage::builder()
        .title("Compressing…")
        .description("Large files can take several minutes")
        .child(&content)
        .build()
}

async fn choose_output(
    page: &adw::NavigationPage,
    toasts: &adw::ToastOverlay,
    input: &Path,
) -> Option<PathBuf> {
    let window = page.root().and_downcast::<gtk::Window>();
    let dialog = gtk::FileDialog::builder()
        .title("Save Compressed File")
        .initial_name(suggested_name(input))
        .build();
    if let Some(folder) = input.parent() {
        dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
    }

    match dialog.save_future(window.as_ref()).await {
        Ok(file) => {
            let path = file.path();
            if path.is_none() {
                toasts.add_toast(adw::Toast::new("Choose a local folder"));
            }
            path
        }
        Err(error) => {
            if !error.matches(gtk::DialogError::Dismissed) {
                eprintln!("Could not open the file chooser: {error}");
                toasts.add_toast(adw::Toast::new("Could not open the file chooser"));
            }
            None
        }
    }
}

fn suggested_name(input: &Path) -> String {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    format!("{stem}-compressed.pdf")
}

fn show_result(
    page: &adw::NavigationPage,
    toasts: &adw::ToastOverlay,
    output: &Path,
    result: Result<Sizes, Error>,
) {
    match result {
        Ok(sizes) => {
            let toast = adw::Toast::builder()
                .title(format!(
                    "Reduced from {} to {}",
                    glib::format_size(sizes.before),
                    glib::format_size(sizes.after)
                ))
                .button_label("Show in Files")
                .build();
            let file = gio::File::for_path(output);
            toast.connect_button_clicked(move |_| {
                gtk::FileLauncher::new(Some(&file)).open_containing_folder(
                    gtk::Window::NONE,
                    gio::Cancellable::NONE,
                    |result| {
                        if let Err(error) = result {
                            eprintln!("Could not show the file: {error}");
                        }
                    },
                );
            });
            toasts.add_toast(toast);
        }
        Err(error) => {
            let (heading, body) = match error {
                Error::NotSmaller => (
                    "File Not Compressed",
                    "The result would not be smaller than the original, so it was not saved. \
                     Try a lower quality."
                        .to_owned(),
                ),
                error => ("Could Not Compress the File", error.to_string()),
            };
            let dialog = adw::AlertDialog::new(Some(heading), Some(&body));
            dialog.add_response("close", "_Close");
            dialog.present(Some(page));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_a_name() {
        let name = suggested_name(Path::new("/tmp/Informe v1.2.PDF"));
        assert_eq!(name, "Informe v1.2-compressed.pdf");
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

//! The part that every tool shares: choosing the destination, showing progress,
//! cancelling, and reporting the result.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};

use crate::{backend::Error, files, window};

/// What a tool is about to save.
pub struct Job {
    pub dialog_title: &'static str,
    pub suggested_name: String,
    pub folder: Option<PathBuf>,
    pub failure_heading: &'static str,
}

type Handle = Rc<RefCell<Option<glib::JoinHandle<()>>>>;

/// Runs one task at a time on a tool page. Holds weak references, so it can be
/// kept by the widgets of that same page.
#[derive(Clone)]
pub struct Runner {
    page: glib::WeakRef<adw::NavigationPage>,
    stack: glib::WeakRef<gtk::Stack>,
    toasts: glib::WeakRef<adw::ToastOverlay>,
    handle: Handle,
}

/// Creates the page of a tool. `options` is replaced by a progress view while a
/// task is running.
pub fn page(
    title: &str,
    progress_title: &str,
    options: &impl IsA<gtk::Widget>,
    toasts: &adw::ToastOverlay,
) -> (adw::NavigationPage, Runner) {
    let cancel = gtk::Button::builder()
        .label("_Cancel")
        .use_underline(true)
        .halign(gtk::Align::Center)
        .css_classes(["pill"])
        .build();

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .build();
    stack.add_named(options, Some("options"));
    stack.add_named(&progress(progress_title, &cancel), Some("progress"));

    let page = window::page(title, &adw::HeaderBar::new(), &stack);
    let runner = Runner {
        page: page.downgrade(),
        stack: stack.downgrade(),
        toasts: toasts.downgrade(),
        handle: Handle::default(),
    };

    cancel.connect_clicked(glib::clone!(
        #[strong]
        runner,
        move |_| runner.cancel()
    ));
    // Closing the window must not leave a process running.
    stack.connect_unrealize(glib::clone!(
        #[strong]
        runner,
        move |_| runner.cancel()
    ));

    (page, runner)
}

impl Runner {
    /// Asks where to save and runs `work` with that path. On success, `work`
    /// returns the message for the user.
    pub fn save<F>(&self, job: Job, work: F)
    where
        F: AsyncFnOnce(&Path) -> Result<String, Error> + 'static,
    {
        let runner = self.clone();
        let handle = glib::spawn_future_local(async move {
            let (Some(page), Some(toasts)) = (runner.page.upgrade(), runner.toasts.upgrade())
            else {
                return;
            };
            let parent = page.root().and_downcast::<gtk::Window>();
            let Some(output) = files::save(
                parent.as_ref(),
                &toasts,
                job.dialog_title,
                &job.suggested_name,
                job.folder.as_deref(),
            )
            .await
            else {
                return;
            };

            runner.set_busy(true);
            let result = work(&output).await;
            runner.set_busy(false);

            match result {
                Ok(message) => toasts.add_toast(success_toast(&message, &output)),
                Err(error) => show_error(&page, job.failure_heading, &error),
            }
        });
        self.handle.replace(Some(handle));
    }

    fn cancel(&self) {
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
        self.set_busy(false);
    }

    fn set_busy(&self, busy: bool) {
        if let (Some(page), Some(stack)) = (self.page.upgrade(), self.stack.upgrade()) {
            page.set_can_pop(!busy);
            stack.set_visible_child_name(if busy { "progress" } else { "options" });
        }
    }
}

fn progress(title: &str, cancel: &gtk::Button) -> adw::StatusPage {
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
        .title(title)
        .description("Large files can take several minutes")
        .child(&content)
        .build()
}

fn success_toast(message: &str, output: &Path) -> adw::Toast {
    let toast = adw::Toast::builder()
        .title(message)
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
    toast
}

fn show_error(page: &adw::NavigationPage, heading: &str, error: &Error) {
    let heading = match error {
        Error::NotSmaller => "File Not Compressed",
        _ => heading,
    };
    let dialog = adw::AlertDialog::new(Some(heading), Some(&error.to_string()));
    dialog.add_response("close", "_Close");
    dialog.present(Some(page));
}

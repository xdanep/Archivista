// SPDX-License-Identifier: GPL-3.0-or-later

//! The part that every tool shares: choosing the destination, showing progress,
//! cancelling, and reporting the result.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::{gettext, gettext_f, ngettext_f};
use crate::{backend::Error, files};

/// A single file that a tool is about to save.
pub struct Job {
    pub dialog_title: String,
    pub suggested_name: String,
    pub folder: Option<PathBuf>,
    pub failure_heading: String,
}

/// Several files that a tool is about to save in one folder.
pub struct FolderJob {
    pub dialog_title: String,
    pub names: Vec<String>,
    pub folder: Option<PathBuf>,
    pub failure_heading: String,
}

/// Where a task writes, and which file to show when it is done.
struct Destination {
    path: PathBuf,
    result: PathBuf,
}

type Handle = Rc<RefCell<Option<glib::JoinHandle<()>>>>;

/// What the tools of a page share: the open files, where to show messages, and
/// how many tasks are running.
#[derive(Clone)]
pub struct Tasks {
    page: glib::WeakRef<adw::NavigationPage>,
    store: glib::WeakRef<gio::ListStore>,
    toasts: glib::WeakRef<adw::ToastOverlay>,
    running: Rc<Cell<u32>>,
}

impl Tasks {
    pub fn new(
        page: &adw::NavigationPage,
        store: &gio::ListStore,
        toasts: &adw::ToastOverlay,
    ) -> Self {
        Self {
            page: page.downgrade(),
            store: store.downgrade(),
            toasts: toasts.downgrade(),
            running: Rc::default(),
        }
    }

    /// Goes back to the welcome page if there are no files left. While a task is
    /// running, it waits for it to finish.
    pub fn leave_if_empty(&self) {
        if !self.is_done() {
            return;
        }
        // Not while the button that removed the file is handling it.
        let tasks = self.clone();
        glib::idle_add_local_once(move || {
            // Files may have been added in the meantime.
            if !tasks.is_done() {
                return;
            }
            if let Some(navigation) = tasks
                .page
                .upgrade()
                .and_then(|page| page.ancestor(adw::NavigationView::static_type()))
                .and_downcast::<adw::NavigationView>()
            {
                navigation.pop_to_tag("welcome");
            }
        });
    }

    /// Whether there are no files left and no task is running.
    fn is_done(&self) -> bool {
        let empty = self
            .store
            .upgrade()
            .is_none_or(|store| store.n_items() == 0);
        empty && self.running.get() == 0
    }

    fn set_running(&self, running: bool) {
        let count = if running {
            self.running.get() + 1
        } else {
            self.running.get().saturating_sub(1)
        };
        self.running.set(count);
        self.leave_if_empty();
    }
}

/// Runs one task at a time for a tool. Holds weak references, so it can be
/// kept by the widgets of that same tool.
#[derive(Clone)]
pub struct Runner {
    stack: glib::WeakRef<gtk::Stack>,
    progress_bar: glib::WeakRef<gtk::ProgressBar>,
    tasks: Tasks,
    busy: Rc<Cell<bool>>,
    handle: Handle,
}

/// Creates the view of a tool. `options` is replaced by a progress view while a
/// task is running.
pub fn view(
    progress_title: &str,
    options: &impl IsA<gtk::Widget>,
    tasks: &Tasks,
) -> (gtk::Stack, Runner) {
    let cancel = gtk::Button::builder()
        .label(gettext("_Cancel"))
        .use_underline(true)
        .halign(gtk::Align::Center)
        .css_classes(["pill"])
        .build();

    // Only for tasks that report their progress.
    let progress_bar = gtk::ProgressBar::builder()
        .show_text(true)
        .visible(false)
        .build();

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .build();
    stack.add_named(options, Some("options"));
    stack.add_named(
        &progress(progress_title, &progress_bar, &cancel),
        Some("progress"),
    );

    let runner = Runner {
        stack: stack.downgrade(),
        progress_bar: progress_bar.downgrade(),
        tasks: tasks.clone(),
        busy: Rc::default(),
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

    (stack, runner)
}

impl Runner {
    /// Asks where to save and runs `work` with that path. On success, `work`
    /// returns the message for the user.
    pub fn save<F>(&self, job: Job, work: F)
    where
        F: AsyncFnOnce(&Path) -> Result<String, Error> + 'static,
    {
        let choose = async move |parent: &gtk::Stack, toasts: &adw::ToastOverlay| {
            let path = files::save(
                parent.root().and_downcast().as_ref(),
                toasts,
                &job.dialog_title,
                &job.suggested_name,
                job.folder.as_deref(),
            )
            .await?;
            Some(Destination {
                result: path.clone(),
                path,
            })
        };
        self.start(job.failure_heading, choose, work);
    }

    /// Like `save`, but asks for a folder, and for confirmation if any of the
    /// files is already there.
    pub fn save_in_folder<F>(&self, job: FolderJob, work: F)
    where
        F: AsyncFnOnce(&Path) -> Result<String, Error> + 'static,
    {
        let choose = async move |parent: &gtk::Stack, toasts: &adw::ToastOverlay| {
            let path = files::choose_folder(
                parent.root().and_downcast().as_ref(),
                toasts,
                &job.dialog_title,
                job.folder.as_deref(),
            )
            .await?;
            let existing = existing(&path, &job.names);
            if !existing.is_empty() && !confirm_replace(parent, &existing).await {
                return None;
            }
            Some(Destination {
                result: path.join(job.names.first()?),
                path,
            })
        };
        self.start(job.failure_heading, choose, work);
    }

    fn start<C, F>(&self, failure_heading: String, choose: C, work: F)
    where
        C: AsyncFnOnce(&gtk::Stack, &adw::ToastOverlay) -> Option<Destination> + 'static,
        F: AsyncFnOnce(&Path) -> Result<String, Error> + 'static,
    {
        let runner = self.clone();
        let handle = glib::spawn_future_local(async move {
            let (Some(stack), Some(toasts)) =
                (runner.stack.upgrade(), runner.tasks.toasts.upgrade())
            else {
                return;
            };
            let Some(destination) = choose(&stack, &toasts).await else {
                return;
            };

            runner.set_busy(true);
            let result = work(&destination.path).await;
            runner.set_busy(false);

            // Some tasks do not create every file, such as the first one.
            let shown = if destination.result.exists() {
                destination.result
            } else {
                destination.path
            };
            match result {
                Ok(message) => toasts.add_toast(success_toast(&message, &shown)),
                Err(error) => show_error(&stack, &failure_heading, &error),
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

    /// Shows how much of the task is done, from 0 to 1, described by `text`.
    pub fn set_progress(&self, fraction: f64, text: &str) {
        if let Some(progress_bar) = self.progress_bar.upgrade() {
            progress_bar.set_fraction(fraction);
            progress_bar.set_text(Some(text));
            progress_bar.set_visible(true);
        }
    }

    fn set_busy(&self, busy: bool) {
        if self.busy.replace(busy) == busy {
            return;
        }
        if let Some(progress_bar) = self.progress_bar.upgrade() {
            progress_bar.set_visible(false);
        }
        self.tasks.set_running(busy);
        if let Some(stack) = self.stack.upgrade() {
            stack.set_visible_child_name(if busy { "progress" } else { "options" });
        }
    }
}

fn existing<'a>(folder: &Path, names: &'a [String]) -> Vec<&'a str> {
    names
        .iter()
        .map(String::as_str)
        .filter(|name| folder.join(name).exists())
        .collect()
}

async fn confirm_replace(parent: &gtk::Stack, existing: &[&str]) -> bool {
    let (heading, body) = match existing {
        [name] => (
            gettext("Replace File?"),
            gettext_f(
                "“{name}” already exists in that folder. Its contents will be lost.",
                &[("name", name)],
            ),
        ),
        [name, rest @ ..] => (
            gettext("Replace Files?"),
            ngettext_f(
                "“{name}” and {count} more file already exist in that folder. Their contents will be lost.",
                "“{name}” and {count} more files already exist in that folder. Their contents will be lost.",
                rest.len() as u32,
                &[("name", name)],
            ),
        ),
        [] => return true,
    };
    let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
    dialog.add_responses(&[
        ("cancel", &gettext("_Cancel")),
        ("replace", &gettext("_Replace")),
    ]);
    dialog.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(parent)).await == "replace"
}

fn progress(title: &str, progress_bar: &gtk::ProgressBar, cancel: &gtk::Button) -> adw::StatusPage {
    let spinner = gtk::Spinner::builder()
        .spinning(true)
        .width_request(48)
        .height_request(48)
        .halign(gtk::Align::Center)
        .build();
    // The progress bar, when there is one, already shows that work is going on.
    progress_bar
        .bind_property("visible", &spinner, "visible")
        .invert_boolean()
        .sync_create()
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 36);
    content.append(&spinner);
    content.append(
        &adw::Clamp::builder()
            .maximum_size(300)
            .child(progress_bar)
            .build(),
    );
    content.append(cancel);

    adw::StatusPage::builder()
        .title(title)
        .description(gettext("Large files can take several minutes"))
        .child(&content)
        .build()
}

fn success_toast(message: &str, output: &Path) -> adw::Toast {
    let toast = adw::Toast::builder()
        .title(message)
        .button_label(gettext("Show in Files"))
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

fn show_error(parent: &gtk::Stack, heading: &str, error: &Error) {
    let heading = match error {
        Error::NotSmaller => &gettext("File Not Compressed"),
        _ => heading,
    };
    let dialog = adw::AlertDialog::new(Some(heading), Some(&error.to_string()));
    dialog.add_response("close", &gettext("_Close"));
    dialog.present(Some(parent));
}

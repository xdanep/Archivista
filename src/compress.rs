// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::{gettext, gettext_f, gettext_noop, ngettext_f};
use crate::{
    backend::{self, Error, Quality},
    files,
    task::{self, FolderJob, Job, Runner, Tasks},
    widgets, workspace,
};

const QUALITIES: [(Quality, &str, &str); 4] = [
    (
        Quality::Screen,
        gettext_noop("Smallest"),
        gettext_noop("72 dpi images, for screens"),
    ),
    (
        Quality::Ebook,
        gettext_noop("Balanced"),
        gettext_noop("150 dpi images, for reading and sharing"),
    ),
    (
        Quality::Printer,
        gettext_noop("High"),
        gettext_noop("300 dpi images, for printing"),
    ),
    (
        Quality::Prepress,
        gettext_noop("Maximum"),
        gettext_noop("300 dpi images and original colors, for professional printing"),
    ),
];

/// Compresses every open file, one after the other.
pub fn view(selection: &gtk::SingleSelection, tasks: &Tasks) -> gtk::Widget {
    let store = workspace::store(selection);
    let quality = Rc::new(Cell::new(Quality::Ebook));

    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    list.bind_model(
        Some(&store),
        glib::clone!(
            #[weak]
            store,
            #[upgrade_or_panic]
            move |item| {
                let file = item.downcast_ref::<gio::File>().expect("a list of files");
                let row = workspace::file_row(file);
                row.add_suffix(&workspace::remove_button(&row, &store));
                row.upcast()
            }
        ),
    );
    let files_group = adw::PreferencesGroup::builder()
        .title(gettext("Files"))
        .build();
    files_group.add(&list);

    let button = widgets::action_button(&gettext("_Compress…"));
    let button_group = adw::PreferencesGroup::new();
    button_group.add(&button);

    let options = adw::PreferencesPage::new();
    options.add(&files_group);
    options.add(&widgets::radio_group(
        &gettext("Quality"),
        &QUALITIES,
        &quality,
        || {},
    ));
    options.add(&button_group);

    let update = glib::clone!(
        #[weak]
        files_group,
        #[weak]
        button,
        move |store: &gio::ListStore| {
            let count = store.n_items();
            button.set_sensitive(count > 0);
            files_group.set_description(Some(&ngettext_f(
                "{count} file will be compressed",
                "{count} files will be compressed",
                count,
                &[],
            )));
        }
    );
    update(&store);
    store.connect_items_changed(move |store, _, _, _| update(store));

    let (view, runner) = task::view(&gettext("Compressing…"), &options, tasks);

    button.connect_clicked(glib::clone!(
        #[weak]
        store,
        move |_| {
            let inputs = workspace::path_list(&store);
            match inputs.as_slice() {
                [] => {}
                [input] => compress_one(input.clone(), quality.get(), &runner),
                _ => compress_all(inputs, quality.get(), &runner),
            }
        }
    ));

    view.upcast()
}

fn compress_one(input: PathBuf, quality: Quality, runner: &Runner) {
    let job = Job {
        dialog_title: gettext("Save Compressed File"),
        suggested_name: suggested_name(&input),
        folder: files::folder(&input),
        failure_heading: gettext("Could Not Compress the File"),
    };
    runner.save(job, async move |output: &Path| {
        let sizes = backend::compress(&input, output, quality).await?;
        Ok(gettext_f(
            "Reduced from {before} to {after}",
            &[
                ("before", &glib::format_size(sizes.before)),
                ("after", &glib::format_size(sizes.after)),
            ],
        ))
    });
}

/// Compresses the files into one folder. A file that fails does not stop the
/// rest.
fn compress_all(inputs: Vec<PathBuf>, quality: Quality, runner: &Runner) {
    let names = unique(inputs.iter().map(|input| suggested_name(input)).collect());
    let job = FolderJob {
        dialog_title: gettext("Choose Where to Save the Files"),
        names: names.clone(),
        folder: inputs.first().and_then(|input| files::folder(input)),
        failure_heading: gettext("Could Not Compress All the Files"),
    };
    let progress = runner.clone();
    runner.save_in_folder(job, async move |folder: &Path| {
        let total = inputs.len();
        let mut report = Report::default();
        for (done, (input, name)) in inputs.iter().zip(&names).enumerate() {
            progress.set_progress(
                done as f64 / total as f64,
                &ngettext_f(
                    "{done} of {count} file compressed",
                    "{done} of {count} files compressed",
                    total as u32,
                    &[("done", &done.to_string())],
                ),
            );
            let result = backend::compress(input, &folder.join(name), quality).await;
            report.add(input, result);
        }
        report.finish()
    });
}

/// What happened to each of several files.
#[derive(Default)]
struct Report {
    compressed: u32,
    before: u64,
    after: u64,
    /// Files that could not be made smaller, which are left as they are.
    not_smaller: u32,
    errors: Vec<Error>,
}

impl Report {
    fn add(&mut self, input: &Path, result: Result<backend::Sizes, Error>) {
        match result {
            Ok(sizes) => {
                self.compressed += 1;
                self.before += sizes.before;
                self.after += sizes.after;
            }
            Err(Error::NotSmaller) => self.not_smaller += 1,
            Err(error) => self.errors.push(Error::InFile {
                name: files::name(input),
                error: Box::new(error),
            }),
        }
    }

    /// The message for the user, or the error if any file failed.
    fn finish(self) -> Result<String, Error> {
        if self.compressed == 0 && self.errors.is_empty() {
            return Err(Error::NotSmaller);
        }

        let mut summary = Vec::new();
        if self.compressed > 0 {
            summary.push(ngettext_f(
                "Compressed {count} file, from {before} to {after}.",
                "Compressed {count} files, from {before} to {after}.",
                self.compressed,
                &[
                    ("before", &glib::format_size(self.before)),
                    ("after", &glib::format_size(self.after)),
                ],
            ));
        }
        if self.not_smaller > 0 {
            summary.push(ngettext_f(
                "{count} file could not be made smaller.",
                "{count} files could not be made smaller.",
                self.not_smaller,
                &[],
            ));
        }
        let summary = summary.join(" ");

        if self.errors.is_empty() {
            Ok(summary)
        } else {
            Err(Error::Several {
                summary,
                errors: self.errors,
            })
        }
    }
}

/// Numbers the names that repeat, as files with the same name can come from
/// different folders.
fn unique(names: Vec<String>) -> Vec<String> {
    let mut taken: Vec<String> = Vec::new();
    for name in names {
        let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, "pdf"));
        let mut candidate = name.clone();
        let mut number = 2;
        while taken.contains(&candidate) {
            candidate = format!("{stem} ({number}).{extension}");
            number += 1;
        }
        taken.push(candidate);
    }
    taken
}

fn suggested_name(input: &Path) -> String {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    // Translators: name suggested for the new file, without the extension.
    gettext_f("{name}-compressed", &[("name", &stem)]) + ".pdf"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_a_name() {
        let name = suggested_name(Path::new("/tmp/Informe v1.2.PDF"));
        assert_eq!(name, "Informe v1.2-compressed.pdf");
    }

    #[test]
    fn numbers_repeated_names() {
        let names = ["a.pdf", "b.pdf", "a.pdf", "a.pdf"]
            .map(String::from)
            .to_vec();
        assert_eq!(unique(names), ["a.pdf", "b.pdf", "a (2).pdf", "a (3).pdf"]);
    }

    #[test]
    fn reports_the_results() {
        let sizes = |before, after| Ok(backend::Sizes { before, after });
        let mut report = Report::default();
        report.add(Path::new("/a.pdf"), sizes(3000, 1000));
        report.add(Path::new("/b.pdf"), Err(Error::NotSmaller));
        let message = report.finish().unwrap();
        assert!(
            message.contains(glib::format_size(3000).as_str()),
            "{message}"
        );
        assert!(
            message.contains(glib::format_size(1000).as_str()),
            "{message}"
        );
        assert!(message.contains("smaller"), "{message}");

        let mut report = Report::default();
        report.add(Path::new("/a.pdf"), Err(Error::NotSmaller));
        assert!(matches!(report.finish(), Err(Error::NotSmaller)));

        let mut report = Report::default();
        report.add(Path::new("/a.pdf"), sizes(3000, 1000));
        report.add(Path::new("/b.pdf"), Err(Error::PasswordRequired));
        let Err(Error::Several { errors, .. }) = report.finish() else {
            panic!("the error is not reported");
        };
        assert!(matches!(&errors[..], [Error::InFile { name, .. }] if name == "b.pdf"));
    }
}

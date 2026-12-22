// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;

use crate::i18n::{gettext, gettext_noop, ngettext_f};
use crate::{
    backend, files,
    ranges::{self, PageRange},
    task::{self, FolderJob, Job, Runner, Tasks},
    widgets, workspace,
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Range,
    Ranges,
    Pages,
}

const MODES: [(Mode, &str, &str); 3] = [
    (
        Mode::Range,
        gettext_noop("Page Range"),
        gettext_noop("Extract pages into a single PDF"),
    ),
    (
        Mode::Ranges,
        gettext_noop("Several Ranges"),
        gettext_noop("Create a PDF for each range"),
    ),
    (
        Mode::Pages,
        gettext_noop("Every Page"),
        gettext_noop("Create a PDF for each page"),
    ),
];

/// The widgets that depend on the mode and on the number of pages.
#[derive(Clone, glib::Downgrade)]
pub struct Controls {
    range_group: adw::PreferencesGroup,
    first: adw::SpinRow,
    last: adw::SpinRow,
    ranges_group: adw::PreferencesGroup,
    ranges: adw::EntryRow,
    button: gtk::Button,
}

pub fn view(selection: &gtk::SingleSelection, tasks: &Tasks) -> gtk::Widget {
    let input = Rc::new(RefCell::new(None::<PathBuf>));
    let mode = Rc::new(Cell::new(Mode::Range));
    // Zero until it is known.
    let pages = Rc::new(Cell::new(0));

    let controls = Controls {
        range_group: adw::PreferencesGroup::new(),
        first: adw::SpinRow::with_range(1.0, 1.0, 1.0),
        last: adw::SpinRow::with_range(1.0, 1.0, 1.0),
        ranges_group: adw::PreferencesGroup::new(),
        ranges: adw::EntryRow::builder().title(gettext("Ranges")).build(),
        button: widgets::action_button(&gettext("_Split…")),
    };
    controls.first.set_title(&gettext("From Page"));
    controls.last.set_title(&gettext("To Page"));
    controls.range_group.add(&controls.first);
    controls.range_group.add(&controls.last);
    controls.ranges_group.add(&controls.ranges);

    let refresh = Rc::new(glib::clone!(
        #[weak]
        controls,
        #[strong]
        mode,
        #[strong]
        pages,
        move || controls.refresh(mode.get(), pages.get())
    ));
    refresh();

    let on_change = glib::clone!(
        #[strong]
        refresh,
        move || refresh()
    );
    let mode_group = widgets::radio_group(&gettext("Pages to Extract"), &MODES, &mode, on_change);
    let button_group = adw::PreferencesGroup::new();
    button_group.add(&controls.button);

    let options = adw::PreferencesPage::new();
    options.add(&workspace::file_group(selection));
    options.add(&mode_group);
    options.add(&controls.range_group);
    options.add(&controls.ranges_group);
    options.add(&button_group);

    // Keep the range in order by moving the other end.
    controls.first.connect_value_notify(glib::clone!(
        #[weak(rename_to = last)]
        controls.last,
        move |first| last.set_value(last.value().max(first.value()))
    ));
    controls.last.connect_value_notify(glib::clone!(
        #[weak(rename_to = first)]
        controls.first,
        move |last| first.set_value(first.value().min(last.value()))
    ));
    controls.ranges.connect_changed(glib::clone!(
        #[strong]
        refresh,
        move |_| refresh()
    ));

    let (view, runner) = task::view(&gettext("Splitting…"), &options, tasks);

    controls.button.connect_clicked(glib::clone!(
        #[weak]
        controls,
        #[strong]
        input,
        #[strong]
        mode,
        #[strong]
        pages,
        move |_| {
            if let Some(input) = &*input.borrow() {
                controls.split(input, mode.get(), pages.get(), &runner);
            }
        }
    ));

    // Reads the number of pages of each file that is chosen.
    let loading = Rc::new(Cell::new(None::<glib::JoinHandle<()>>));
    workspace::watch_file(
        selection,
        glib::clone!(
            #[weak]
            mode_group,
            #[weak]
            controls,
            #[strong]
            loading,
            move |path| {
                if let Some(previous) = loading.take() {
                    previous.abort();
                }
                input.replace(path.clone());
                pages.set(0);
                refresh();
                let Some(path) = path else {
                    mode_group.set_description(None);
                    return;
                };
                mode_group.set_description(Some(&gettext("Reading the document…")));
                loading.set(Some(glib::spawn_future_local(glib::clone!(
                    #[weak]
                    mode_group,
                    #[weak]
                    controls,
                    #[strong]
                    pages,
                    #[strong]
                    refresh,
                    async move {
                        match backend::page_count(&path).await {
                            Ok(count) => {
                                pages.set(count);
                                mode_group.set_description(Some(&ngettext_f(
                                    "The document has {count} page",
                                    "The document has {count} pages",
                                    count,
                                    &[],
                                )));
                                controls.first.set_range(1.0, count.into());
                                controls.last.set_range(1.0, count.into());
                                controls.first.set_value(1.0);
                                controls.last.set_value(count.into());
                                refresh();
                            }
                            Err(error) => {
                                mode_group.set_description(Some(&glib::markup_escape_text(
                                    &error.to_string(),
                                )));
                            }
                        }
                    }
                ))));
            }
        ),
    );
    view.connect_unrealize(move |_| {
        if let Some(loading) = loading.take() {
            loading.abort();
        }
    });

    view.upcast()
}

impl Controls {
    fn refresh(&self, mode: Mode, pages: u32) {
        self.range_group.set_visible(mode == Mode::Range);
        self.ranges_group.set_visible(mode == Mode::Ranges);
        self.range_group.set_sensitive(pages > 0);
        self.ranges_group.set_sensitive(pages > 0);

        // Nothing can be said about the ranges without the number of pages.
        let ranges = if pages > 0 {
            ranges::parse(&self.ranges.text(), pages)
        } else {
            Ok(Vec::new())
        };
        let message = match &ranges {
            Ok(ranges) => match ranges.len() {
                0 => gettext("For example: 1-7, 9-10, 23-40"),
                count => ngettext_f(
                    "{count} PDF will be created",
                    "{count} PDFs will be created",
                    count as u32,
                    &[],
                ),
            },
            Err(error) => error.to_string(),
        };
        self.ranges_group
            .set_description(Some(&glib::markup_escape_text(&message)));
        if ranges.is_err() {
            self.ranges.add_css_class("error");
        } else {
            self.ranges.remove_css_class("error");
        }

        let valid = mode != Mode::Ranges || ranges.is_ok_and(|ranges| !ranges.is_empty());
        self.button.set_sensitive(pages > 0 && valid);
    }

    fn split(&self, input: &Path, mode: Mode, pages: u32, runner: &Runner) {
        let input = input.to_path_buf();
        let folder = files::folder(&input);

        match mode {
            Mode::Range => {
                // Take into account a number that is still being typed.
                self.first.update();
                self.last.update();
                let range = PageRange {
                    first: self.first.value() as u32,
                    last: self.last.value() as u32,
                };
                let job = Job {
                    dialog_title: gettext("Save Extracted Pages"),
                    suggested_name: range_name(&input, range),
                    folder,
                    failure_heading: gettext("Could Not Split the File"),
                };
                runner.save(job, async move |output: &Path| {
                    backend::extract(&input, range, output).await?;
                    Ok(ngettext_f(
                        "Extracted {count} page",
                        "Extracted {count} pages",
                        range.len(),
                        &[],
                    ))
                });
            }
            Mode::Ranges => {
                let Ok(ranges) = ranges::parse(&self.ranges.text(), pages) else {
                    return;
                };
                let names: Vec<_> = ranges.iter().map(|&r| range_name(&input, r)).collect();
                let job = folder_job(folder, &names);
                runner.save_in_folder(job, async move |folder: &Path| {
                    backend::split_ranges(&input, &ranges, &names, folder).await?;
                    Ok(created(names.len()))
                });
            }
            Mode::Pages => {
                let names = page_names(&input, pages);
                let job = folder_job(folder, &names);
                runner.save_in_folder(job, async move |folder: &Path| {
                    backend::split_pages(&input, &names, folder).await?;
                    Ok(created(names.len()))
                });
            }
        }
    }
}

fn folder_job(folder: Option<PathBuf>, names: &[String]) -> FolderJob {
    FolderJob {
        dialog_title: gettext("Choose Where to Save the Files"),
        names: names.to_vec(),
        folder,
        failure_heading: gettext("Could Not Split the File"),
    }
}

fn created(count: usize) -> String {
    ngettext_f(
        "Created {count} PDF",
        "Created {count} PDFs",
        count as u32,
        &[],
    )
}

fn stem(input: &Path) -> String {
    input
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn range_name(input: &Path, range: PageRange) -> String {
    format!("{}-{range}.pdf", stem(input))
}

/// One name per page, padded with zeros so that they sort correctly.
fn page_names(input: &Path, pages: u32) -> Vec<String> {
    let stem = stem(input);
    let width = pages.to_string().len();
    (1..=pages)
        .map(|page| format!("{stem}-{page:0width$}.pdf"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_files() {
        let input = Path::new("/tmp/Informe v1.2.pdf");
        let range = PageRange { first: 9, last: 10 };
        assert_eq!(range_name(input, range), "Informe v1.2-9-10.pdf");

        let names = page_names(input, 12);
        assert_eq!(names.len(), 12);
        assert_eq!(names[0], "Informe v1.2-01.pdf");
        assert_eq!(names[11], "Informe v1.2-12.pdf");
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;

use crate::{
    backend,
    ranges::{self, PageRange},
    task::{self, FolderJob, Job, Runner},
    widgets,
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Range,
    Ranges,
    Pages,
}

const MODES: [(Mode, &str, &str); 3] = [
    (Mode::Range, "Page Range", "Extract pages into a single PDF"),
    (
        Mode::Ranges,
        "Several Ranges",
        "Create a PDF for each range",
    ),
    (Mode::Pages, "Every Page", "Create a PDF for each page"),
];

const FAILURE: &str = "Could Not Split the File";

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

pub fn page(input: PathBuf, toasts: &adw::ToastOverlay) -> adw::NavigationPage {
    let mode = Rc::new(Cell::new(Mode::Range));
    // Zero until it is known.
    let pages = Rc::new(Cell::new(0));

    let controls = Controls {
        range_group: adw::PreferencesGroup::new(),
        first: adw::SpinRow::with_range(1.0, 1.0, 1.0),
        last: adw::SpinRow::with_range(1.0, 1.0, 1.0),
        ranges_group: adw::PreferencesGroup::new(),
        ranges: adw::EntryRow::builder().title("Ranges").build(),
        button: widgets::action_button("_Split…"),
    };
    controls.first.set_title("From Page");
    controls.last.set_title("To Page");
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
    let mode_group = widgets::radio_group("Pages to Extract", &MODES, &mode, on_change);
    mode_group.set_description(Some("Reading the document…"));
    let button_group = adw::PreferencesGroup::new();
    button_group.add(&controls.button);

    let options = adw::PreferencesPage::new();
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

    let (page, runner) = task::page("Split", "Splitting…", &options, toasts);

    controls.button.connect_clicked(glib::clone!(
        #[weak]
        controls,
        #[strong]
        input,
        #[strong]
        mode,
        #[strong]
        pages,
        move |_| controls.split(&input, mode.get(), pages.get(), &runner)
    ));

    glib::spawn_future_local(glib::clone!(
        #[weak]
        mode_group,
        #[weak]
        controls,
        async move {
            match backend::page_count(&input).await {
                Ok(count) => {
                    pages.set(count);
                    mode_group.set_description(Some(&match count {
                        1 => "The document has 1 page".to_owned(),
                        _ => format!("The document has {count} pages"),
                    }));
                    controls.first.set_range(1.0, count.into());
                    controls.last.set_range(1.0, count.into());
                    controls.last.set_value(count.into());
                    refresh();
                }
                Err(error) => {
                    mode_group.set_description(Some(&glib::markup_escape_text(&error.to_string())));
                }
            }
        }
    ));

    page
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
                0 => "For example: 1-7, 9-10, 23-40".to_owned(),
                1 => "1 PDF will be created".to_owned(),
                count => format!("{count} PDFs will be created"),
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
        let folder = input.parent().map(Path::to_path_buf);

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
                    dialog_title: "Save Extracted Pages",
                    suggested_name: range_name(&input, range),
                    folder,
                    failure_heading: FAILURE,
                };
                runner.save(job, async move |output: &Path| {
                    backend::extract(&input, range, output).await?;
                    Ok(match range.len() {
                        1 => "Extracted 1 page".to_owned(),
                        count => format!("Extracted {count} pages"),
                    })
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
        dialog_title: "Choose Where to Save the Files",
        names: names.to_vec(),
        folder,
        failure_heading: FAILURE,
    }
}

fn created(count: usize) -> String {
    match count {
        1 => "Created 1 PDF".to_owned(),
        _ => format!("Created {count} PDFs"),
    }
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

// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;

use crate::{
    backend::{self, Quality},
    task::{self, Job},
    widgets,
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

pub fn page(input: PathBuf, toasts: &adw::ToastOverlay) -> adw::NavigationPage {
    let quality = Rc::new(Cell::new(Quality::Ebook));
    let button = widgets::action_button("_Compress…");
    let button_group = adw::PreferencesGroup::new();
    button_group.add(&button);

    let options = adw::PreferencesPage::new();
    options.add(&widgets::radio_group(
        "Quality",
        &QUALITIES,
        &quality,
        || {},
    ));
    options.add(&button_group);

    let (page, runner) = task::page("Compress", "Compressing…", &options, toasts);

    button.connect_clicked(move |_| {
        let job = Job {
            dialog_title: "Save Compressed File",
            suggested_name: suggested_name(&input),
            folder: input.parent().map(Path::to_path_buf),
            failure_heading: "Could Not Compress the File",
        };
        let (input, quality) = (input.clone(), quality.get());
        runner.save(job, async move |output: &Path| {
            let sizes = backend::compress(&input, output, quality).await?;
            Ok(format!(
                "Reduced from {} to {}",
                glib::format_size(sizes.before),
                glib::format_size(sizes.after)
            ))
        });
    });

    page
}

fn suggested_name(input: &Path) -> String {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    format!("{stem}-compressed.pdf")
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

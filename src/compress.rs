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
    let button = gtk::Button::builder()
        .label("_Compress…")
        .use_underline(true)
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();

    let options = options(&quality, &button);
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

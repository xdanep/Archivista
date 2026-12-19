// SPDX-License-Identifier: GPL-3.0-or-later

//! File choosers and checks shared by every page.

use std::path::{Path, PathBuf};

use adw::prelude::*;
use gtk::gio;

use crate::i18n::gettext;

pub async fn open(parent: Option<&gtk::Window>, toasts: &adw::ToastOverlay) -> Vec<gio::File> {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(&gettext("PDF files")));
    filter.add_mime_type("application/pdf");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);

    let dialog = gtk::FileDialog::builder()
        .title(gettext("Open Files"))
        .filters(&filters)
        .build();

    match dialog.open_multiple_future(parent).await {
        Ok(list) => list.iter::<gio::File>().flatten().collect(),
        Err(error) => {
            report(&error, toasts);
            Vec::new()
        }
    }
}

pub async fn save(
    parent: Option<&gtk::Window>,
    toasts: &adw::ToastOverlay,
    title: &str,
    suggested_name: &str,
    folder: Option<&Path>,
) -> Option<PathBuf> {
    let dialog = gtk::FileDialog::builder()
        .title(title)
        .initial_name(suggested_name)
        .build();
    if let Some(folder) = folder {
        dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
    }

    match dialog.save_future(parent).await {
        Ok(file) => local_path(&file, toasts),
        Err(error) => {
            report(&error, toasts);
            None
        }
    }
}

pub async fn choose_folder(
    parent: Option<&gtk::Window>,
    toasts: &adw::ToastOverlay,
    title: &str,
    initial: Option<&Path>,
) -> Option<PathBuf> {
    let dialog = gtk::FileDialog::builder().title(title).build();
    if let Some(folder) = initial {
        dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
    }

    match dialog.select_folder_future(parent).await {
        Ok(folder) => local_path(&folder, toasts),
        Err(error) => {
            report(&error, toasts);
            None
        }
    }
}

fn local_path(file: &gio::File, toasts: &adw::ToastOverlay) -> Option<PathBuf> {
    let path = file.path();
    if path.is_none() {
        toasts.add_toast(adw::Toast::new(&gettext("Choose a local folder")));
    }
    path
}

fn report(error: &gtk::glib::Error, toasts: &adw::ToastOverlay) {
    if !error.matches(gtk::DialogError::Dismissed) {
        eprintln!("Could not open the file chooser: {error}");
        toasts.add_toast(adw::Toast::new(&gettext("Could not open the file chooser")));
    }
}

/// Paths of the PDF files, telling the user when some were left out.
pub fn local_pdfs(files: &[gio::File], toasts: &adw::ToastOverlay) -> Vec<PathBuf> {
    let paths: Vec<PathBuf> = files.iter().filter_map(local_pdf).collect();
    if paths.len() < files.len() {
        toasts.add_toast(adw::Toast::new(&gettext(
            "Only local PDF files can be opened",
        )));
    }
    paths
}

/// Cheap check by file name, or by type for names without the extension; qpdf
/// validates the contents later.
fn local_pdf(file: &gio::File) -> Option<PathBuf> {
    file.path().filter(|path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
            || has_pdf_type(file)
    })
}

fn has_pdf_type(file: &gio::File) -> bool {
    file.query_info(
        gio::FILE_ATTRIBUTE_STANDARD_CONTENT_TYPE,
        gio::FileQueryInfoFlags::NONE,
        gio::Cancellable::NONE,
    )
    .ok()
    .and_then(|info| info.content_type())
    .is_some_and(|kind| gio::content_type_is_a(&kind, "application/pdf"))
}

/// The last component of a path, for display.
pub fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_local_pdfs() {
        let path = |path| local_pdf(&gio::File::for_path(path));
        assert!(path("/tmp/a.pdf").is_some());
        assert!(path("/tmp/A & B.PDF").is_some());
        assert!(path("/tmp/a.png").is_none());
        assert!(path("/tmp/pdf").is_none());

        let folder = tempfile::tempdir().unwrap();
        let unnamed = folder.path().join("document");
        std::fs::write(&unnamed, "%PDF-1.5\n").unwrap();
        assert!(local_pdf(&gio::File::for_path(unnamed)).is_some());

        assert!(local_pdf(&gio::File::for_uri("https://example.com/a.pdf")).is_none());
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

//! File choosers and checks shared by every page.

use std::{
    ffi::OsString,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use adw::prelude::*;
use gtk::{gio, glib};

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

fn report(error: &glib::Error, toasts: &adw::ToastOverlay) {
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

/// The folder where the user has the file. In a sandbox such as Flatpak, files
/// are opened through the document portal, from a path that means nothing to the
/// user. `None` if the real one is not known.
pub fn folder(path: &Path) -> Option<PathBuf> {
    const HOST_PATH: &str = "xattr::document-portal.host-path";

    let host_path = gio::File::for_path(path)
        .query_info(
            HOST_PATH,
            gio::FileQueryInfoFlags::NONE,
            gio::Cancellable::NONE,
        )
        .ok()
        .and_then(|info| info.attribute_as_string(HOST_PATH))
        .map(|value| unescape(&value));
    let path = match &host_path {
        Some(host_path) => host_path,
        None if path.starts_with(glib::user_runtime_dir().join("doc")) => return None,
        None => path,
    };
    path.parent().map(Path::to_path_buf)
}

/// GIO writes the bytes of extended attributes that are not ASCII as `\xc3`.
fn unescape(value: &str) -> PathBuf {
    let mut bytes = Vec::new();
    let mut rest = value;
    while let Some(start) = rest.find("\\x") {
        bytes.extend(&rest.as_bytes()[..start]);
        let code = rest.get(start + 2..start + 4);
        match code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                rest = &rest[start + 4..];
            }
            None => {
                bytes.extend(b"\\x");
                rest = &rest[start + 2..];
            }
        }
    }
    bytes.extend(rest.as_bytes());
    OsString::from_vec(bytes).into()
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

    #[test]
    fn finds_the_folder() {
        let path = Path::new("/tmp/a b/c.pdf");
        assert_eq!(folder(path).unwrap(), Path::new("/tmp/a b"));
        let unknown = glib::user_runtime_dir().join("doc/0/c.pdf");
        assert_eq!(folder(&unknown), None);
    }

    #[test]
    fn unescapes_host_paths() {
        assert_eq!(unescape("/a b/\\xc3\\xb1.pdf"), Path::new("/a b/ñ.pdf"));
        assert_eq!(unescape("/a\\xzz\\x"), Path::new("/a\\xzz\\x"));
    }
}

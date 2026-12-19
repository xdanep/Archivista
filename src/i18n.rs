// SPDX-License-Identifier: GPL-3.0-or-later

//! Translations with gettext. `make translations` compiles the files in `po`.

use std::path::{Path, PathBuf};

use gettextrs::LocaleCategory;
pub use gettextrs::gettext;

const DOMAIN: &str = "archivista";

/// Must be called at the start of `main`.
pub fn init() {
    // SAFETY: no other thread is running yet.
    unsafe { gettextrs::setlocale(LocaleCategory::LcAll, "") };
    let result = gettextrs::bindtextdomain(DOMAIN, locale_folder())
        .and_then(|_| gettextrs::bind_textdomain_codeset(DOMAIN, "UTF-8"))
        .and_then(|_| gettextrs::textdomain(DOMAIN));
    if let Err(error) = result {
        eprintln!("Could not load the translations: {error}");
    }
}

/// Uses the translations of the libraries that come with the app, as in the
/// AppImage. Must be called once they have started, as they choose their own
/// folder when they do.
pub fn use_bundled_libraries() {
    let folder = locale_folder();
    let languages: Vec<_> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    for domain in ["gtk40", "libadwaita"] {
        let file = format!("LC_MESSAGES/{domain}.mo");
        if languages
            .iter()
            .any(|language| language.path().join(&file).exists())
        {
            let _ = gettextrs::bindtextdomain(domain, &folder);
        }
    }
}

/// Found relative to the program, so that it works wherever it is installed.
fn locale_folder() -> PathBuf {
    if cfg!(debug_assertions) {
        return Path::new(env!("CARGO_MANIFEST_DIR")).join("target/locale");
    }
    std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()?.parent()?.join("share/locale")))
        .unwrap_or_else(|| "/usr/share/locale".into())
}

/// Marks a constant for translation. Call `gettext` when showing it.
pub const fn gettext_noop(message: &'static str) -> &'static str {
    message
}

/// Translates a message and fills in its `{named}` values.
pub fn gettext_f(message: &str, values: &[(&str, &str)]) -> String {
    fill(&gettext(message), values)
}

/// Like `gettext_f`, choosing the plural form for `count`, which is also
/// available as `{count}`.
pub fn ngettext_f(singular: &str, plural: &str, count: u32, values: &[(&str, &str)]) -> String {
    let number = count.to_string();
    let mut all = vec![("count", number.as_str())];
    all.extend(values);
    fill(&gettextrs::ngettext(singular, plural, count), &all)
}

/// Goes through the text only once, as values may contain braces themselves.
fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let (before, from) = rest.split_at(start);
        result.push_str(before);
        let value = from.find('}').and_then(|end| {
            let (_, value) = values.iter().find(|(name, _)| *name == &from[1..end])?;
            Some((value, end + 1))
        });
        match value {
            Some((value, end)) => {
                result.push_str(value);
                rest = &from[end..];
            }
            None => {
                result.push('{');
                rest = &from[1..];
            }
        }
    }
    result + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_values() {
        let values = [("a", "{b}"), ("b", "ñ")];
        assert_eq!(fill("{a} y {b}.", &values), "{b} y ñ.");
        assert_eq!(fill("{x} {a", &values), "{x} {a");
        assert_eq!(
            ngettext_f("{count} page", "{count} pages", 1, &[]),
            "1 page"
        );
        assert_eq!(
            ngettext_f("{count} page", "{count} pages", 3, &[]),
            "3 pages"
        );
    }
}

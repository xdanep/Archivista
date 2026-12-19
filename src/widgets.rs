// SPDX-License-Identifier: GPL-3.0-or-later

//! Small widgets shared by the tool pages.

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use gtk::glib;

use crate::i18n::gettext;

/// The main button of a page.
pub fn action_button(label: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(label)
        .use_underline(true)
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build()
}

/// Rows to choose one of several values, given with their title and subtitle,
/// which are translated here.
/// `selected` holds the initial value and is kept up to date.
pub fn radio_group<T: Copy + PartialEq + 'static>(
    title: &str,
    choices: &[(T, &str, &str)],
    selected: &Rc<Cell<T>>,
    on_change: impl Fn() + Clone + 'static,
) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();

    let mut first: Option<gtk::CheckButton> = None;
    for &(value, title, subtitle) in choices {
        let check = gtk::CheckButton::builder()
            .active(value == selected.get())
            .valign(gtk::Align::Center)
            .build();
        check.set_group(first.as_ref());
        check.connect_toggled(glib::clone!(
            #[strong]
            selected,
            #[strong]
            on_change,
            move |check| {
                if check.is_active() {
                    selected.set(value);
                    on_change();
                }
            }
        ));

        let row = adw::ActionRow::builder()
            .title(gettext(title))
            .subtitle(gettext(subtitle))
            .activatable_widget(&check)
            .build();
        row.add_prefix(&check);
        group.add(&row);
        first.get_or_insert(check);
    }

    group
}

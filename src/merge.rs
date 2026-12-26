// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::i18n::{gettext, ngettext_f};
use crate::{
    backend, files,
    task::{self, Job, Tasks},
    widgets, workspace,
};

pub fn view(selection: &gtk::SingleSelection, tasks: &Tasks) -> gtk::Widget {
    let store = workspace::store(selection);
    let list = file_list(selection);

    let group = workspace::files_group(&store);
    group.add(&list);

    let button = widgets::action_button(&gettext("_Merge…"));
    let button_group = adw::PreferencesGroup::new();
    button_group.add(&button);

    let options = adw::PreferencesPage::new();
    options.add(&group);
    options.add(&button_group);

    let update = glib::clone!(
        #[weak]
        group,
        #[weak]
        list,
        #[weak]
        button,
        move |store: &gio::ListStore| {
            let enough = store.n_items() >= 2;
            button.set_sensitive(enough);
            list.set_visible(store.n_items() > 0);
            group.set_description(Some(&if enough {
                gettext("They are joined in this order. Drag to rearrange them.")
            } else {
                gettext("Add at least two files to merge them")
            }));
        }
    );
    update(&store);
    store.connect_items_changed(move |store, _, _, _| update(store));

    let (view, runner) = task::view(&gettext("Merging…"), &options, tasks);

    button.connect_clicked(glib::clone!(
        #[weak]
        store,
        move |_| {
            let inputs = workspace::path_list(&store);
            let job = Job {
                dialog_title: gettext("Save Merged File"),
                suggested_name: // Translators: name suggested for the new file, without the extension.
                    gettext("merged") + ".pdf",
                folder: inputs.first().and_then(|path| files::folder(path)),
                failure_heading: gettext("Could Not Merge the Files"),
            };
            runner.save(job, async move |output: &Path| {
                let pages = backend::merge(&inputs, output).await?;
                Ok(ngettext_f(
                    "Created a PDF with {count} page",
                    "Created a PDF with {count} pages",
                    pages,
                    &[],
                ))
            });
        }
    ));

    view.upcast()
}

/// Moves a file in the list, keeping the one chosen for the other tools.
fn move_file(selection: &gtk::SingleSelection, from: i32, to: i32) -> bool {
    let store = workspace::store(selection);
    let chosen = selection.selected_item();
    let moved = move_item(&store, from, to);
    if let Some(position) = chosen.and_then(|chosen| store.find(&chosen)) {
        selection.set_selected(position);
    }
    moved
}

/// Moves an item to another position. Returns whether anything changed.
fn move_item(store: &gio::ListStore, from: i32, to: i32) -> bool {
    let valid = 0..store.n_items() as i32;
    if from == to || !valid.contains(&from) || !valid.contains(&to) {
        return false;
    }
    let Some(item) = store.item(from as u32) else {
        return false;
    };
    // A single change, so that the selections keep the chosen file.
    let (first, last) = (from.min(to) as u32, from.max(to) as u32);
    let mut items: Vec<glib::Object> = (first..=last).filter_map(|i| store.item(i)).collect();
    items.remove(from as usize - first as usize);
    items.insert(to as usize - first as usize, item);
    store.splice(first, last - first + 1, &items);
    true
}

fn file_list(selection: &gtk::SingleSelection) -> gtk::ListBox {
    let store = workspace::store(selection);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();

    list.bind_model(
        Some(&store),
        glib::clone!(
            #[weak]
            list,
            #[weak]
            selection,
            #[upgrade_or_panic]
            move |item| {
                let file = item.downcast_ref::<gio::File>().expect("a list of files");
                file_row(file, &list, &selection).upcast()
            }
        ),
    );

    let drop = gtk::DropTarget::new(gtk::ListBoxRow::static_type(), gdk::DragAction::MOVE);
    drop.connect_motion(glib::clone!(
        #[weak]
        list,
        #[upgrade_or]
        gdk::DragAction::empty(),
        move |_, _, y| {
            match list.row_at_y(y as i32) {
                Some(row) => list.drag_highlight_row(&row),
                None => list.drag_unhighlight_row(),
            }
            gdk::DragAction::MOVE
        }
    ));
    drop.connect_leave(glib::clone!(
        #[weak]
        list,
        move |_| list.drag_unhighlight_row()
    ));
    drop.connect_drop(glib::clone!(
        #[weak]
        list,
        #[weak]
        selection,
        #[upgrade_or]
        false,
        move |_, value, _, y| {
            list.drag_unhighlight_row();
            let (Ok(row), Some(target)) = (value.get::<gtk::ListBoxRow>(), list.row_at_y(y as i32))
            else {
                return false;
            };
            // The row may have been removed while it was being dragged.
            row.parent().as_ref() == Some(list.upcast_ref())
                && move_file(&selection, row.index(), target.index())
        }
    ));
    list.add_controller(drop);

    list
}

fn file_row(
    file: &gio::File,
    list: &gtk::ListBox,
    selection: &gtk::SingleSelection,
) -> adw::ActionRow {
    let row = workspace::file_row(file);

    let handle = gtk::Image::from_icon_name("list-drag-handle-symbolic");
    handle.add_css_class("dim-label");
    row.add_prefix(&handle);

    let menu = gio::Menu::new();
    menu.append(Some(&gettext("Move _Up")), Some("row.move-up"));
    menu.append(Some(&gettext("Move _Down")), Some("row.move-down"));
    let menu_button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .tooltip_text(gettext("Move"))
        .menu_model(&menu)
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    row.add_suffix(&menu_button);

    let remove = workspace::remove_button(&row, &workspace::store(selection));
    row.add_suffix(&remove);

    add_move_actions(&row, &menu_button, list, selection);
    add_drag_source(&row);
    row
}

/// Reordering without dragging: from the menu, or with Alt and the arrow keys.
fn add_move_actions(
    row: &adw::ActionRow,
    menu_button: &gtk::MenuButton,
    list: &gtk::ListBox,
    selection: &gtk::SingleSelection,
) {
    let actions = gio::SimpleActionGroup::new();
    let shortcuts = gtk::ShortcutController::new();

    for (name, trigger, offset) in [("move-up", "<Alt>Up", -1), ("move-down", "<Alt>Down", 1)] {
        let shift = glib::clone!(
            #[weak]
            row,
            #[weak]
            list,
            #[weak]
            selection,
            move || {
                let target = row.index() + offset;
                if move_file(&selection, row.index(), target)
                    && let Some(moved) = list.row_at_index(target)
                {
                    // Moving creates a new row: keep the focus on the file.
                    moved.grab_focus();
                }
            }
        );

        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(glib::clone!(
            #[strong]
            shift,
            move |_, _| shift()
        ));
        actions.add_action(&action);

        menu_button.connect_active_notify(glib::clone!(
            #[weak]
            row,
            #[weak]
            selection,
            move |_| {
                let target = row.index() + offset;
                let count = selection.n_items() as i32;
                action.set_enabled((0..count).contains(&target));
            }
        ));

        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(trigger),
            Some(gtk::CallbackAction::new(move |_, _| {
                shift();
                glib::Propagation::Stop
            })),
        ));
    }

    row.insert_action_group("row", Some(&actions));
    row.add_controller(shortcuts);
}

fn add_drag_source(row: &adw::ActionRow) {
    let drag = gtk::DragSource::builder()
        .actions(gdk::DragAction::MOVE)
        .build();
    drag.connect_prepare(glib::clone!(
        #[weak]
        row,
        #[upgrade_or]
        None,
        move |source, x, y| {
            source.set_icon(
                Some(&gtk::WidgetPaintable::new(Some(&row))),
                x as i32,
                y as i32,
            );
            let row = row.upcast_ref::<gtk::ListBoxRow>();
            Some(gdk::ContentProvider::for_value(&row.to_value()))
        }
    ));
    row.add_controller(drag);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_items() {
        let store = gio::ListStore::new::<gio::File>();
        let files = ["/a", "/b", "/c"].map(gio::File::for_path);
        store.extend_from_slice(&files);
        let order = || {
            workspace::path_list(&store)
                .iter()
                .map(|path| files::name(path))
                .collect::<String>()
        };

        assert!(move_item(&store, 0, 2));
        assert_eq!(order(), "bca");
        assert!(move_item(&store, 2, 1));
        assert_eq!(order(), "bac");
        assert!(!move_item(&store, 0, -1));
        assert!(!move_item(&store, 2, 3));
        assert!(!move_item(&store, 1, 1));
        assert_eq!(order(), "bac");
    }

    fn combo_row(widget: &gtk::Widget) -> Option<adw::ComboRow> {
        if let Some(row) = widget.downcast_ref::<adw::ComboRow>() {
            return Some(row.clone());
        }
        std::iter::successors(widget.first_child(), |child| child.next_sibling())
            .find_map(|child| combo_row(&child))
    }

    /// Changing the list used to crash GTK when other tools show the chosen file.
    /// A single test, since GTK only works from the thread that started it.
    #[test]
    fn keeps_the_selections_in_sync() {
        if adw::init().is_err() {
            eprintln!("Skipped: there is no display");
            return;
        }
        let settle = || while glib::MainContext::default().iteration(false) {};

        for chosen in 0..3 {
            let store = gio::ListStore::new::<gio::File>();
            store.extend_from_slice(&["/a", "/b", "/c"].map(gio::File::for_path));
            let selection = gtk::SingleSelection::new(Some(store.clone()));
            let _group = workspace::file_group(&selection);
            let _list = file_list(&selection);
            selection.set_selected(chosen);
            settle();
            store.remove_all();
            settle();
            assert_eq!(selection.selected_item(), None);
        }

        for chosen in 0..4 {
            for from in 0..4 {
                // Without a target, the file is removed.
                for to in (0..4).map(Some).chain([None]) {
                    let store = gio::ListStore::new::<gio::File>();
                    store.extend_from_slice(&["/a", "/b", "/c", "/d"].map(gio::File::for_path));
                    let selection = gtk::SingleSelection::new(Some(store.clone()));
                    let groups = [(); 2].map(|_| workspace::file_group(&selection));
                    let rows = groups
                        .each_ref()
                        .map(|group| combo_row(group.upcast_ref()).expect("a row to choose"));
                    let _list = file_list(&selection);

                    rows[0].set_selected(chosen);
                    settle();
                    assert_eq!(selection.selected(), chosen);
                    let file = selection.selected_item();

                    match to {
                        Some(to) => {
                            move_file(&selection, from, to);
                        }
                        None => store.remove(from as u32),
                    }
                    settle();

                    if to.is_some() || from as u32 != chosen {
                        assert_eq!(selection.selected_item(), file);
                    }
                    for row in &rows {
                        assert_eq!(row.selected(), selection.selected());
                    }
                }
            }
        }
    }
}

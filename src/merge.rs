// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::i18n::{gettext, ngettext_f};
use crate::{
    backend, files,
    task::{self, Job},
    widgets,
};

pub fn page(inputs: &[PathBuf], toasts: &adw::ToastOverlay) -> adw::NavigationPage {
    let store = gio::ListStore::new::<gio::File>();
    append(&store, inputs);

    let list = file_list(&store);

    let add = gtk::Button::builder()
        .child(
            &adw::ButtonContent::builder()
                .icon_name("list-add-symbolic")
                .label(gettext("_Add Files…"))
                .use_underline(true)
                .build(),
        )
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Files"))
        .header_suffix(&add)
        .build();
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

    add.connect_clicked(glib::clone!(
        #[weak]
        store,
        #[weak]
        toasts,
        move |button| {
            let parent = button.root().and_downcast::<gtk::Window>();
            glib::spawn_future_local(async move {
                let chosen = files::open(parent.as_ref(), &toasts).await;
                append(&store, &files::local_pdfs(&chosen, &toasts));
            });
        }
    ));

    // Files dropped here are added, instead of starting over with them.
    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    drop.connect_drop(glib::clone!(
        #[weak]
        store,
        #[weak]
        toasts,
        #[upgrade_or]
        false,
        move |_, value, _, _| {
            let Ok(dropped) = value.get::<gdk::FileList>() else {
                return false;
            };
            append(&store, &files::local_pdfs(&dropped.files(), &toasts));
            true
        }
    ));
    options.add_controller(drop);

    let (page, runner) = task::page(&gettext("Merge"), &gettext("Merging…"), &options, toasts);

    button.connect_clicked(glib::clone!(
        #[weak]
        store,
        move |_| {
            let inputs = paths(&store);
            let job = Job {
                dialog_title: gettext("Save Merged File"),
                suggested_name: // Translators: name suggested for the new file, without the extension.
                    gettext("merged") + ".pdf",
                folder: inputs
                    .first()
                    .and_then(|path| path.parent())
                    .map(Path::to_path_buf),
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

    page
}

fn append(store: &gio::ListStore, paths: &[PathBuf]) {
    let files: Vec<gio::File> = paths.iter().map(gio::File::for_path).collect();
    store.extend_from_slice(&files);
}

fn paths(store: &gio::ListStore) -> Vec<PathBuf> {
    store
        .iter::<gio::File>()
        .flatten()
        .filter_map(|file| file.path())
        .collect()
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
    store.remove(from as u32);
    store.insert(to as u32, &item);
    true
}

fn file_list(store: &gio::ListStore) -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();

    list.bind_model(
        Some(store),
        glib::clone!(
            #[weak]
            list,
            #[weak]
            store,
            #[upgrade_or_panic]
            move |item| {
                let file = item.downcast_ref::<gio::File>().expect("a list of files");
                file_row(file, &list, &store).upcast()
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
        store,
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
                && move_item(&store, row.index(), target.index())
        }
    ));
    list.add_controller(drop);

    list
}

fn file_row(file: &gio::File, list: &gtk::ListBox, store: &gio::ListStore) -> adw::ActionRow {
    let path = file.path().unwrap_or_default();
    let folder = path.parent().unwrap_or(Path::new(""));

    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title_lines(1)
        .subtitle_lines(1)
        .build();
    // Set after disabling markup: file names are plain text.
    row.set_title(&files::name(&path));
    row.set_subtitle(&folder.to_string_lossy());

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

    let remove = gtk::Button::builder()
        .icon_name("list-remove-symbolic")
        .tooltip_text(gettext("Remove"))
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    remove.connect_clicked(glib::clone!(
        #[weak]
        row,
        #[weak]
        store,
        move |_| {
            if let Ok(index) = u32::try_from(row.index()) {
                store.remove(index);
            }
        }
    ));
    row.add_suffix(&remove);

    add_move_actions(&row, &menu_button, list, store);
    add_drag_source(&row);
    row
}

/// Reordering without dragging: from the menu, or with Alt and the arrow keys.
fn add_move_actions(
    row: &adw::ActionRow,
    menu_button: &gtk::MenuButton,
    list: &gtk::ListBox,
    store: &gio::ListStore,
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
            store,
            move || {
                let target = row.index() + offset;
                if move_item(&store, row.index(), target)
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
            store,
            move |_| {
                let target = row.index() + offset;
                action.set_enabled((0..store.n_items() as i32).contains(&target));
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
        append(&store, &["/a", "/b", "/c"].map(PathBuf::from));
        let order = || {
            paths(&store)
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
}

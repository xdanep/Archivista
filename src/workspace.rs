// SPDX-License-Identifier: GPL-3.0-or-later

//! The page with the open files and a view for each tool.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::gettext;
use crate::{APP_NAME, compress, files, merge, rotate, split, task::Tasks, window};

const TAG: &str = "files";

/// Below this width, the views are switched from the bottom of the window.
const NARROW: &str = "max-width: 600sp";

#[derive(Clone)]
pub struct Workspace {
    pub page: adw::NavigationPage,
    store: gio::ListStore,
}

impl Workspace {
    pub fn new(toasts: &adw::ToastOverlay, paths: &[PathBuf]) -> Self {
        let store = gio::ListStore::new::<gio::File>();
        add(&store, paths);
        // The file of the tools that work on one, shared by all of them.
        let selection = gtk::SingleSelection::new(Some(store.clone()));

        let page = adw::NavigationPage::builder()
            .title(APP_NAME)
            .tag(TAG)
            .build();
        let tasks = Tasks::new(&page, toasts);

        let stack = adw::ViewStack::new();
        let views = [
            (
                "compress",
                gettext("Compress"),
                "package-x-generic-symbolic",
                compress::view(&selection, &tasks),
            ),
            (
                "split",
                gettext("Split"),
                "edit-cut-symbolic",
                split::view(&selection, &tasks),
            ),
            (
                "merge",
                gettext("Merge"),
                "list-add-symbolic",
                merge::view(&selection, &tasks),
            ),
            (
                "rotate",
                gettext("Rotate"),
                "object-rotate-right-symbolic",
                rotate::view(&selection, &tasks),
            ),
        ];
        for (name, title, icon, view) in &views {
            stack.add_titled_with_icon(view, Some(name), title, icon);
        }
        // Several files are most likely meant to be merged.
        if store.n_items() > 1 {
            stack.set_visible_child_name("merge");
        }

        let add_button = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(gettext("Add Files"))
            .action_name("win.open")
            .build();
        let switcher = adw::ViewSwitcher::builder()
            .stack(&stack)
            .policy(adw::ViewSwitcherPolicy::Wide)
            .build();
        let header = adw::HeaderBar::builder().title_widget(&switcher).build();
        header.pack_start(&add_button);
        header.pack_end(&window::main_menu());
        let switcher_bar = adw::ViewSwitcherBar::builder().stack(&stack).build();

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.add_bottom_bar(&switcher_bar);
        toolbar.set_content(Some(&stack));

        let narrow = adw::Breakpoint::new(
            adw::BreakpointCondition::parse(NARROW).expect("the condition is valid"),
        );
        narrow.add_setter(
            &header,
            "title-widget",
            Some(&None::<gtk::Widget>.to_value()),
        );
        narrow.add_setter(&switcher_bar, "reveal", Some(&true.to_value()));
        let content = adw::BreakpointBin::builder()
            .width_request(360)
            .height_request(300)
            .child(&toolbar)
            .build();
        content.add_breakpoint(narrow);
        // Nothing else keeps the selection, which the views only watch.
        content.connect_destroy(move |_| {
            let _ = &selection;
        });
        page.set_child(Some(&content));

        // Without files, the welcome page is shown again.
        store.connect_items_changed(glib::clone!(
            #[weak]
            page,
            move |store, _, _, _| {
                if store.n_items() > 0 || tasks.is_running() {
                    return;
                }
                // Not while the button that removed the file is handling it.
                glib::idle_add_local_once(glib::clone!(
                    #[weak]
                    page,
                    move || {
                        if let Some(navigation) = page
                            .ancestor(adw::NavigationView::static_type())
                            .and_downcast::<adw::NavigationView>()
                        {
                            navigation.pop_to_tag("welcome");
                        }
                    }
                ));
            }
        ));

        Self { page, store }
    }

    /// Adds the files that are not open yet.
    pub fn add(&self, paths: &[PathBuf]) {
        add(&self.store, paths);
    }

    /// Whether this is the page shown by `navigation`, or one below it.
    pub fn is_open_in(&self, navigation: &adw::NavigationView) -> bool {
        navigation.find_page(TAG).as_ref() == Some(&self.page)
    }
}

fn add(store: &gio::ListStore, paths: &[PathBuf]) {
    let mut open: Vec<PathBuf> = path_list(store);
    let mut new = Vec::new();
    for path in paths {
        if !open.contains(path) {
            open.push(path.clone());
            new.push(gio::File::for_path(path));
        }
    }
    store.extend_from_slice(&new);
}

/// The paths of the files, in order.
pub fn path_list(store: &gio::ListStore) -> Vec<PathBuf> {
    store
        .iter::<gio::File>()
        .flatten()
        .filter_map(|file| file.path())
        .collect()
}

/// The list of files behind a selection.
pub fn store(selection: &gtk::SingleSelection) -> gio::ListStore {
    selection
        .model()
        .and_downcast()
        .expect("the selection is made from a list of files")
}

fn selected_path(selection: &gtk::SingleSelection) -> Option<PathBuf> {
    selection
        .selected_item()
        .and_downcast::<gio::File>()
        .and_then(|file| file.path())
}

/// Calls `changed` with the chosen file now, and whenever another is chosen.
/// Waits for the change to finish, so that moving a file in the list, which
/// briefly selects another, is not taken for a change.
pub fn watch_file(selection: &gtk::SingleSelection, changed: impl Fn(Option<PathBuf>) + 'static) {
    let current = RefCell::new(selected_path(selection));
    changed(current.borrow().clone());

    let check = move |selection: &gtk::SingleSelection| {
        let path = selected_path(selection);
        if *current.borrow() != path {
            current.replace(path.clone());
            changed(path);
        }
    };
    let check = Rc::new(check);
    let pending = Rc::new(Cell::new(false));
    selection.connect_selected_item_notify(move |selection| {
        if pending.replace(true) {
            return;
        }
        glib::idle_add_local_once(glib::clone!(
            #[weak]
            selection,
            #[strong]
            check,
            #[strong]
            pending,
            move || {
                pending.set(false);
                check(&selection);
            }
        ));
    });
}

/// Rows to choose the file of a tool that works on one.
pub fn file_group(selection: &gtk::SingleSelection) -> adw::PreferencesGroup {
    let name = gtk::ClosureExpression::with_callback([] as [gtk::Expression; 0], |values| {
        values
            .first()
            .and_then(|value| value.get::<gio::File>().ok())
            .and_then(|file| file.path())
            .map(|path| files::name(&path))
            .unwrap_or_default()
    });
    let row = adw::ComboRow::builder()
        .title(gettext("File"))
        .model(&store(selection))
        .expression(&name)
        .build();
    row.set_selected(selection.selected());
    // Not a property binding: it would change a selection while the list is still
    // telling the others about a moved or removed file, which crashes GTK.
    selection.connect_selected_notify(glib::clone!(
        #[weak]
        row,
        move |selection| {
            glib::idle_add_local_once(glib::clone!(
                #[weak]
                selection,
                #[weak]
                row,
                move || row.set_selected(selection.selected())
            ));
        }
    ));
    row.connect_selected_notify(glib::clone!(
        #[weak]
        selection,
        move |row| {
            glib::idle_add_local_once(glib::clone!(
                #[weak]
                selection,
                #[weak]
                row,
                move || selection.set_selected(row.selected())
            ));
        }
    ));

    let group = adw::PreferencesGroup::new();
    group.add(&row);
    group
}

/// A row that shows a file and its folder.
pub fn file_row(file: &gio::File) -> adw::ActionRow {
    let path = file.path().unwrap_or_default();
    let folder = files::folder(&path).unwrap_or_default();

    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title_lines(1)
        .subtitle_lines(1)
        .build();
    // Set after disabling markup: file names are plain text.
    row.set_title(&files::name(&path));
    row.set_subtitle(&folder.to_string_lossy());
    row
}

/// A button that closes the file of `row`.
pub fn remove_button(row: &adw::ActionRow, store: &gio::ListStore) -> gtk::Button {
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
    remove
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_each_file_once() {
        let store = gio::ListStore::new::<gio::File>();
        add(&store, &["/a.pdf", "/b.pdf"].map(PathBuf::from));
        add(&store, &["/b.pdf", "/c.pdf", "/c.pdf"].map(PathBuf::from));
        let names: Vec<String> = path_list(&store)
            .iter()
            .map(|path| files::name(path))
            .collect();
        assert_eq!(names, ["a.pdf", "b.pdf", "c.pdf"]);
    }
}

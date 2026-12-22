// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

use crate::i18n::{gettext, gettext_f, ngettext_f};
use crate::{
    backend, files,
    task::{self, Job, Tasks},
    widgets, workspace,
};

/// Longest side of the preview, in pixels.
const PREVIEW_SIZE: f32 = 280.0;

pub fn view(selection: &gtk::SingleSelection, tasks: &Tasks) -> gtk::Widget {
    let input = Rc::new(RefCell::new(None::<PathBuf>));
    // Clockwise quarter turns, from 0 to 3.
    let turns = Rc::new(Cell::new(0_u8));
    let texture = Rc::new(RefCell::new(None::<gdk::Texture>));

    let picture = gtk::Picture::builder()
        .alternative_text(gettext("Preview of the first page"))
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    let spinner = gtk::Spinner::builder()
        .spinning(true)
        .width_request(32)
        .height_request(32)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    let unavailable = gtk::Label::builder()
        .label(gettext("Preview not available"))
        .css_classes(["dim-label"])
        .build();
    // The fixed size keeps the buttons in place when the page turns.
    let preview = gtk::Stack::builder()
        .width_request(PREVIEW_SIZE as i32)
        .height_request(PREVIEW_SIZE as i32)
        .build();
    preview.add_named(&spinner, Some("loading"));
    preview.add_named(&picture, Some("picture"));
    preview.add_named(&unavailable, Some("unavailable"));

    let left = turn_button("object-rotate-left-symbolic", &gettext("Rotate Left"));
    let right = turn_button("object-rotate-right-symbolic", &gettext("Rotate Right"));
    let angle = gtk::Label::builder().width_chars(16).build();
    let controls = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .sensitive(false)
        .build();
    controls.append(&left);
    controls.append(&angle);
    controls.append(&right);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 18);
    content.append(&preview);
    content.append(&controls);
    let group = adw::PreferencesGroup::builder()
        .title(gettext("First Page"))
        .build();
    group.add(&content);

    let button = widgets::action_button(&gettext("_Rotate…"));
    let button_group = adw::PreferencesGroup::new();
    button_group.add(&button);

    let options = adw::PreferencesPage::new();
    options.add(&workspace::file_group(selection));
    options.add(&group);
    options.add(&button_group);

    let refresh = Rc::new(glib::clone!(
        #[weak]
        picture,
        #[weak]
        angle,
        #[weak]
        button,
        #[strong]
        turns,
        #[strong]
        texture,
        move || {
            let turns = turns.get();
            angle.set_label(&describe(turns));
            button.set_sensitive(turns != 0);
            let paintable = texture
                .borrow()
                .as_ref()
                .and_then(|texture| turned(texture, turns));
            picture.set_paintable(paintable.as_ref());
        }
    ));
    refresh();

    for (turn_button, step) in [(&left, 3), (&right, 1)] {
        turn_button.connect_clicked(glib::clone!(
            #[strong]
            refresh,
            #[strong]
            turns,
            move |_| {
                turns.set((turns.get() + step) % 4);
                refresh();
            }
        ));
    }

    let (view, runner) = task::view(&gettext("Rotating…"), &options, tasks);

    button.connect_clicked(glib::clone!(
        #[strong]
        input,
        #[strong]
        turns,
        move |_| {
            let Some(input) = input.borrow().clone() else {
                return;
            };
            let job = Job {
                dialog_title: gettext("Save Rotated File"),
                suggested_name: suggested_name(&input),
                folder: files::folder(&input),
                failure_heading: gettext("Could Not Rotate the File"),
            };
            let turns = turns.get();
            runner.save(job, async move |output: &Path| {
                let count = backend::rotate(&input, turns, output).await?;
                Ok(ngettext_f(
                    "Rotated {count} page",
                    "Rotated {count} pages",
                    count,
                    &[],
                ))
            });
        }
    ));

    // Reads each file that is chosen, starting again from no rotation.
    let loading = Rc::new(Cell::new(None::<glib::JoinHandle<()>>));
    workspace::watch_file(
        selection,
        glib::clone!(
            #[weak]
            group,
            #[weak]
            controls,
            #[weak]
            preview,
            #[strong]
            loading,
            move |path| {
                if let Some(previous) = loading.take() {
                    previous.abort();
                }
                input.replace(path.clone());
                turns.set(0);
                texture.replace(None);
                refresh();
                controls.set_sensitive(false);
                let Some(path) = path else {
                    group.set_description(None);
                    preview.set_visible_child_name("unavailable");
                    return;
                };
                group.set_description(Some(&gettext("Reading the document…")));
                preview.set_visible_child_name("loading");
                loading.set(Some(glib::spawn_future_local(load(
                    path,
                    group,
                    controls,
                    preview,
                    texture.clone(),
                    refresh.clone(),
                ))));
            }
        ),
    );
    view.connect_unrealize(move |_| {
        if let Some(loading) = loading.take() {
            loading.abort();
        }
    });

    view.upcast()
}

/// Reads the number of pages and the preview of the first one.
async fn load(
    input: PathBuf,
    group: adw::PreferencesGroup,
    controls: gtk::Box,
    preview: gtk::Stack,
    texture: Rc<RefCell<Option<gdk::Texture>>>,
    refresh: Rc<impl Fn()>,
) {
    match backend::page_count(&input).await {
        Ok(count) => {
            group.set_description(Some(&ngettext_f(
                "{count} page will be rotated",
                "All {count} pages will be rotated",
                count,
                &[],
            )));
            controls.set_sensitive(true);
        }
        Err(error) => {
            group.set_description(Some(&glib::markup_escape_text(&error.to_string())));
            preview.set_visible_child_name("unavailable");
            return;
        }
    }

    // The file can be rotated even if the preview fails.
    let image = match backend::preview(&input).await {
        Ok(image) => gdk::Texture::from_bytes(&glib::Bytes::from_owned(image))
            .inspect_err(|error| eprintln!("Could not load the preview: {error}"))
            .ok(),
        Err(error) => {
            eprintln!("Could not create the preview: {error}");
            None
        }
    };
    let name = if image.is_some() {
        "picture"
    } else {
        "unavailable"
    };
    texture.replace(image);
    refresh();
    preview.set_visible_child_name(name);
}

fn turn_button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .css_classes(["circular"])
        .build()
}

fn describe(turns: u8) -> String {
    match turns {
        0 => gettext("Not rotated"),
        1 => gettext("90° to the right"),
        2 => gettext("180°"),
        _ => gettext("90° to the left"),
    }
}

/// The page scaled to fit the preview and turned, with a thin border so that it
/// stands out on a light background.
fn turned(texture: &gdk::Texture, turns: u8) -> Option<gdk::Paintable> {
    let (width, height) = (texture.width() as f32, texture.height() as f32);
    let scale = PREVIEW_SIZE / width.max(height);
    let (width, height) = (width * scale, height * scale);
    let (final_width, final_height) = if turns.is_multiple_of(2) {
        (width, height)
    } else {
        (height, width)
    };

    let snapshot = gtk::Snapshot::new();
    snapshot.translate(&graphene::Point::new(final_width / 2.0, final_height / 2.0));
    snapshot.rotate(f32::from(turns) * 90.0);
    let bounds = graphene::Rect::new(-width / 2.0, -height / 2.0, width, height);
    snapshot.append_scaled_texture(texture, gsk::ScalingFilter::Trilinear, &bounds);
    snapshot.append_border(
        &gsk::RoundedRect::from_rect(bounds, 0.0),
        &[1.0; 4],
        &[gdk::RGBA::new(0.5, 0.5, 0.5, 0.5); 4],
    );
    snapshot.to_paintable(Some(&graphene::Size::new(final_width, final_height)))
}

fn suggested_name(input: &Path) -> String {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    // Translators: name suggested for the new file, without the extension.
    gettext_f("{name}-rotated", &[("name", &stem)]) + ".pdf"
}

use egui::{Align, Button, Key, Label, RichText, ScrollArea, Sense, TextEdit, Ui, vec2};
use rustel_runtime::samples::SampleLibrary;

use super::Palette;
use crate::settings::{
    Library, List, Permission, Settings,
    samples::{Cache, Progress, Target},
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Page {
    Samples,
    Imports,
}

impl Page {
    pub fn of(request: &Permission) -> Self {
        match request.list() {
            List::Samples => Self::Samples,
            List::Imports | List::Orchestras => Self::Imports,
        }
    }
}

#[derive(PartialEq)]
pub(super) enum Row {
    Grant(Permission),
    Source(usize),
}

pub(super) enum Action {
    Grant(Option<Permission>, Permission),
    Source(Option<usize>, String),
    Toggle(usize),
    Remove(Row),
    Reject(Permission),
    Cache(Target),
}

impl Action {
    pub fn apply(self, settings: &mut Settings, cache: &Cache) -> Result<(), String> {
        let sources = &mut settings.library.imports;
        match self {
            Self::Grant(old, entry) => {
                if let Some(old) = old {
                    old.change(settings, false);
                }
                entry.change(settings, true);
            }
            Self::Source(index, text) => {
                let mut source = Library::sample_source(&text)?;
                if sources
                    .iter()
                    .enumerate()
                    .any(|(i, s)| Some(i) != index && s.spec == source.spec)
                {
                    return Err("Source already added".into());
                }
                if let Some(i) = index {
                    source.enabled = sources[i].enabled;
                    sources[i] = source;
                } else {
                    sources.push(source);
                }
            }
            Self::Toggle(i) => sources[i].enabled = !sources[i].enabled,
            Self::Remove(Row::Source(i)) => {
                sources.remove(i);
            }
            Self::Remove(Row::Grant(entry)) => entry.change(settings, false),
            Self::Reject(request) => {
                if !settings.rejected.contains(&request) {
                    if settings.rejected.len() >= crate::pattern::SLOTS * 32 {
                        settings.rejected.remove(0);
                    }
                    settings.rejected.push(request);
                }
            }
            Self::Cache(target) => cache.request(target)?,
        }
        Ok(())
    }
}

pub(super) enum Edit {
    Remove(Row),
    Write {
        row: Option<Row>,
        list: List,
        text: String,
        focus: bool,
        error: Option<String>,
    },
}

impl Edit {
    fn new(row: Option<Row>, list: List, text: String) -> Self {
        Self::Write {
            row,
            list,
            text,
            focus: true,
            error: None,
        }
    }
}

fn field(ui: &mut Ui, p: Palette, edit: &mut Option<Edit>) -> Option<Action> {
    let Some(Edit::Write {
        row,
        list,
        text,
        focus,
        error,
    }) = edit
    else {
        return None;
    };
    let source = *list == List::Samples && !matches!(row, Some(Row::Grant(_)));
    let mut action = None;
    let mut cancel = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 144. - 2. * ui.spacing().item_spacing.x).max(1.);
        let input = ui
            .add_sized(
                [width, 28.],
                TextEdit::singleline(text)
                    .align(egui::Align2::LEFT_CENTER)
                    .hint_text(if source {
                        "Sample URL or folder"
                    } else {
                        match list {
                            List::Imports => "Allow scripts from a domain, e.g. example.com",
                            List::Orchestras => "Allow .orc files from a domain, e.g. example.com",
                            List::Samples => "Sample source, e.g. example.com/kits/",
                        }
                    })
                    .char_limit(2048),
            )
            .accessible_name("Address");
        if std::mem::take(focus) {
            input.request_focus();
        }
        if input.changed() {
            *error = None;
        }
        if ui.add_sized([68., 28.], Button::new("Save")).clicked()
            || (input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        {
            if source {
                let index = match row {
                    Some(Row::Source(i)) => Some(*i),
                    _ => None,
                };
                action = Some(Action::Source(index, text.clone()));
            } else {
                match list.address(text) {
                    Ok(entry) => {
                        let old = match row {
                            Some(Row::Grant(old)) => Some(old.clone()),
                            _ => None,
                        };
                        action = Some(Action::Grant(old, entry));
                    }
                    Err(message) => {
                        *error = Some(message);
                        *focus = true;
                    }
                }
            }
        }
        cancel = ui.add_sized([76., 28.], Button::new("Cancel")).clicked()
            || ui.input(|i| i.key_pressed(Key::Escape));
    });
    if let Some(message) = error {
        ui.colored_label(p.red, message.as_str());
    }
    if cancel {
        *edit = None;
    }
    action
}

pub(super) fn show(
    ui: &mut Ui,
    p: Palette,
    page: Page,
    requests: &[Permission],
    library: &Library,
    edit: &mut Option<Edit>,
    cache: &Cache,
) -> Option<Action> {
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    ScrollArea::vertical()
        .id_salt(("access", page))
        .min_scrolled_height(28.)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut action = pending(ui, p, page, requests);
            let lists: &[List] = match page {
                Page::Samples => &[List::Samples],
                Page::Imports => &[List::Imports, List::Orchestras],
            };
            for &list in lists {
                let (folder, path) = list.folder(library);
                let native = library
                    .approved_csound
                    .iter()
                    .filter(|_| list == List::Orchestras)
                    .map(|(digest, name)| Permission::Csound {
                        digest: digest.clone(),
                        name: name.clone(),
                    });
                let entries = (!path.is_empty())
                    .then_some(folder)
                    .into_iter()
                    .chain(list.addresses(library))
                    .chain(native);
                for entry in entries {
                    let label = grant_name(
                        &entry,
                        if entry.is_folder() {
                            path
                        } else {
                            entry.target()
                        },
                    );
                    let item = Row::Grant(entry);
                    ui.push_id((list, &label), |ui| {
                        if let Some(change) = row(ui, p, library, edit, item, &label, cache) {
                            action = Some(change);
                        }
                    });
                }
            }
            if page == Page::Samples {
                for (index, source) in library.imports.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        if let Some(change) = row(
                            ui,
                            p,
                            library,
                            edit,
                            Row::Source(index),
                            &source.spec,
                            cache,
                        ) {
                            action = Some(change);
                        }
                    });
                }
            }
            if matches!(edit, Some(Edit::Write { row: None, .. })) {
                action = field(ui, p, edit).or(action);
            } else if edit.is_none() {
                ui.horizontal(|ui| {
                    if let Some(add) = add_menu(ui, page, library, edit) {
                        action = Some(add);
                    }
                    if page == Page::Samples
                        && library.packs.len()
                            + library
                                .imports
                                .iter()
                                .filter(|s| s.enabled && !s.is_local())
                                .count()
                            > 1
                        && cache.status(&Target::All) != Some(Progress::Cached)
                    {
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if cache_button(ui, cache, &Target::All, "Cache all") {
                                action = Some(Action::Cache(Target::All));
                            }
                        });
                    }
                });
            }
            if page == Page::Samples {
                action = defaults(ui, p, library, cache).or(action);
            }
            action
        })
        .inner
}

fn pending(ui: &mut Ui, p: Palette, page: Page, requests: &[Permission]) -> Option<Action> {
    let mut action = None;
    let mut pending = requests.iter().filter(|r| Page::of(r) == page).peekable();
    pending.peek()?;
    ui.colored_label(p.muted, "Pending");
    for request in pending {
        ui.push_id(("pending", request.list(), request.target()), |ui| {
            ui.horizontal(|ui| {
                let label = grant_name(request, request.target());
                name(ui, &label, 160., false);
                let approve = ui
                    .add_sized(
                        [80., 28.],
                        Button::new(RichText::new("Approve").color(p.accent)),
                    )
                    .accessible_name(format!("Approve {label}"));
                if approve.clicked() {
                    action = Some(Action::Grant(None, request.clone()));
                }
                if matches!(request, Permission::Csound { .. }) {
                    approve.on_hover_text(concat!(
                        "Trust this Csound code in all projects. ",
                        "Native code can read files and run programs."
                    ));
                }
                if ui
                    .add_sized([80., 28.], Button::new("Reject"))
                    .accessible_name(format!("Reject {label}"))
                    .clicked()
                {
                    action = Some(Action::Reject(request.clone()));
                }
            });
        });
    }
    ui.separator();
    action
}

fn defaults(ui: &mut Ui, p: Palette, library: &Library, cache: &Cache) -> Option<Action> {
    let mut action = None;

    ui.add_space(4.);
    ui.separator();
    ui.colored_label(p.muted, "Defaults");
    for pack in SampleLibrary::default_sources() {
        ui.push_id(&pack.name, |ui| {
            ui.horizontal(|ui| {
                let mut enabled = library.packs.contains(&pack.name);
                if ui
                    .checkbox(&mut enabled, &pack.name)
                    .on_hover_text(&pack.url)
                    .changed()
                {
                    let entry = Permission::Pack(pack.name.clone());
                    action = Some(if enabled {
                        Action::Grant(None, entry)
                    } else {
                        Action::Remove(Row::Grant(entry))
                    });
                }
                if enabled {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let target = Target::Pack(pack.name.clone());
                        if cache_button(ui, cache, &target, "Cache") {
                            action = Some(Action::Cache(target));
                        }
                    });
                }
            })
        });
    }
    action
}

fn add_menu(ui: &mut Ui, page: Page, library: &Library, edit: &mut Option<Edit>) -> Option<Action> {
    let mut action = None;
    ui.menu_button("+ Add", |ui| {
        let options: &[(List, &str, &str)] = match page {
            Page::Samples => &[(List::Samples, "Sample URL", "Sample folder…")],
            Page::Imports => &[
                (List::Imports, "Script domain…", "Script folder…"),
                (List::Orchestras, "Orchestra domain…", "Orchestra folder…"),
            ],
        };
        for &(list, remote, local) in options {
            if ui.button(remote).clicked() {
                *edit = Some(Edit::new(None, list, String::new()));
                ui.close();
            }
            let (folder, path) = list.folder(library);
            if (list == List::Samples || path.is_empty()) && ui.button(local).clicked() {
                ui.close();
                action = if list == List::Samples {
                    rfd::FileDialog::new()
                        .pick_folder()
                        .map(|path| Action::Source(None, path.display().to_string()))
                } else {
                    Some(Action::Grant(None, folder))
                };
            }
        }
    });
    action
}

fn grant_name(entry: &Permission, name: &str) -> String {
    match entry {
        Permission::Orchestra(_) | Permission::OrchestraFolder => format!("{name}   ·   .orc"),
        Permission::Samples(_) | Permission::SampleFolder => format!("{name}   ·   samples()"),
        _ => name.to_owned(),
    }
}

fn row(
    ui: &mut Ui,
    p: Palette,
    library: &Library,
    edit: &mut Option<Edit>,
    item: Row,
    label: &str,
    cache: &Cache,
) -> Option<Action> {
    if matches!(edit, Some(Edit::Write {row:Some(old), ..}) if old == &item) {
        return field(ui, p, edit);
    }
    ui.horizontal(|ui| {
        if matches!(edit, Some(Edit::Remove(old)) if old == &item) {
            name(ui, label, 160., false);
            if ui
                .add_sized(
                    [80., 28.],
                    Button::new(RichText::new("Remove").color(p.red)),
                )
                .accessible_name(format!("Confirm removal of {label}"))
                .clicked()
            {
                return Some(Action::Remove(item));
            }
            if ui.add_sized([80., 28.], Button::new("Cancel")).clicked()
                || ui.input(|i| i.key_pressed(Key::Escape))
            {
                *edit = None;
            }
            return None;
        }
        let mut target = None;
        let list = match &item {
            Row::Source(i) => {
                let source = &library.imports[*i];
                let mut enabled = source.enabled;
                if ui
                    .checkbox(&mut enabled, "")
                    .accessible_name(format!("Enable {label}"))
                    .changed()
                {
                    return Some(Action::Toggle(*i));
                }
                if enabled && !source.is_local() {
                    target = Some(Target::Import(source.spec.clone()));
                }
                List::Samples
            }
            Row::Grant(grant) => grant.list(),
        };
        let editable = !matches!(&item, Row::Grant(Permission::Csound { .. }));
        if name(
            ui,
            label,
            if target.is_some() { 116. } else { 28. },
            editable,
        ) {
            if let Row::Grant(grant) = &item
                && grant.is_folder()
            {
                return Some(Action::Grant(None, grant.clone()));
            }
            let text = match &item {
                Row::Grant(grant) => grant.target().to_owned(),
                Row::Source(_) => label.to_owned(),
            };
            *edit = Some(Edit::new(Some(item), list, text));
            return None;
        }
        if let Some(target) = target
            && cache_button(ui, cache, &target, "Cache")
        {
            return Some(Action::Cache(target));
        }
        let remove = ui
            .add_sized([28., 28.], Button::new("").frame(false))
            .accessible_name(format!("Remove {label}"))
            .on_hover_text("Remove");
        let c = remove.rect.center();
        let ink = if remove.hovered() || remove.has_focus() {
            p.red
        } else {
            p.muted
        };
        for y in [-4., 4.] {
            let d = vec2(4., y);
            ui.painter().line_segment([c - d, c + d], (1.4, ink));
        }
        if remove.clicked() {
            *edit = Some(Edit::Remove(item));
        }
        None
    })
    .inner
}

fn name(ui: &mut Ui, text: &str, reserve: f32, editable: bool) -> bool {
    let gaps = if reserve == 28. { 1. } else { 2. };
    let width = (ui.available_width() - reserve - gaps * ui.spacing().item_spacing.x).max(1.);
    ui.allocate_ui(vec2(width, 28.), |ui| {
        ui.set_min_width(width);
        let label = Label::new(text).truncate();
        if editable {
            let response = ui
                .add(label.sense(Sense::click()))
                .accessible_name(format!("Edit {text}"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Edit {text}"));
            if response.hovered() || response.has_focus() {
                ui.painter().hline(
                    response.rect.x_range(),
                    response.rect.bottom(),
                    (1., ui.visuals().hyperlink_color),
                );
            }
            response.clicked()
        } else {
            ui.add(label).on_hover_text(text);
            false
        }
    })
    .inner
}

fn cache_button(ui: &mut Ui, cache: &Cache, target: &Target, label: &str) -> bool {
    let status = cache.status(target);
    let text = match status {
        Some(Progress::Cached) => "Cached",
        Some(Progress::Caching) => "Caching…",
        Some(Progress::Loading) => "Loading…",
        Some(Progress::Unavailable) => "Unavailable",
        Some(Progress::Partial(..)) | None => label,
    };
    if text != label {
        ui.add_sized([88., 28.], Label::new(RichText::new(text).weak()));
        return false;
    }
    let hint = match status {
        Some(Progress::Partial(current, total)) => {
            format!("{current}/{total} files cached. Download the rest.")
        }
        _ => "Used sounds are cached automatically. Download all files for offline use.".into(),
    };
    ui.add_sized([88., 28.], Button::new(label).frame(false))
        .on_hover_text(hint)
        .clicked()
}

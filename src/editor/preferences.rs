use std::{fmt::Write as _, sync::Arc};

use egui::{Align2, Button, Frame, RichText, ScrollArea, TextEdit, Ui};

use super::Palette;
use crate::pattern::{Controls, Monitor};
use crate::settings::{self, Events, Library, Permission, Settings, Theme};

pub(super) struct Preferences {
    saved: Arc<Settings>,
    pub draft: Settings,
    error: Option<String>,
    requests: Vec<Permission>,
}

impl Preferences {
    fn observe(&mut self, controls: &Controls, monitor: &Monitor) {
        let bank = controls.bank.lock().expect("patterns");
        let report = monitor.report.lock().expect("report");
        for (pattern, feedback) in bank.iter().zip(&report.slots) {
            if !feedback.requests.is_empty() && pattern.source == *feedback.checked {
                for request in &feedback.requests {
                    if !self.requests.contains(request) {
                        self.requests.push(request.clone());
                    }
                }
            }
        }
    }

    pub fn approve(request: &Permission) -> Option<Self> {
        let mut prefs = Self::new();
        request.change(&mut prefs.draft.library, true);
        prefs.apply();
        prefs.error.is_some().then_some(prefs)
    }

    fn apply(&mut self) {
        if self.draft != *self.saved {
            match settings::save(&self.saved, self.draft.clone()) {
                Ok(()) => {
                    self.saved = settings::current();
                    self.error = None;
                }
                Err(error) => {
                    self.draft = (*self.saved).clone();
                    self.error = Some(error);
                }
            }
        }
    }

    pub fn new() -> Self {
        let saved = settings::current();
        Self {
            draft: (*saved).clone(),
            saved,
            error: None,
            requests: Vec::new(),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        controls: &Controls,
        monitor: &Monitor,
    ) -> bool {
        let current = settings::current();
        if !Arc::ptr_eq(&current, &self.saved) {
            *self = Self::new();
        }
        self.observe(controls, monitor);
        let mut close = false;
        Frame::NONE.inner_margin(16).show(ui, |ui| {
            ui.columns(2, |columns| {
                let [display, input] = columns else { return };
                display.horizontal(|ui| {
                    options(
                        ui,
                        "Theme",
                        &mut self.draft.theme,
                        [
                            (Theme::Dark, "Dark"),
                            (Theme::Light, "Light"),
                            (Theme::Dusk, "Dusk"),
                        ],
                    );
                });
                display.horizontal(|ui| {
                    options(
                        ui,
                        "Highlights",
                        &mut self.draft.events,
                        [
                            (Events::Fade, "Fade"),
                            (Events::Solid, "Solid"),
                            (Events::Off, "Off"),
                        ],
                    );
                });
                input.horizontal(|ui| {
                    ui.checkbox(&mut self.draft.vim, "Vim keys");
                    ui.checkbox(&mut self.draft.live_edit, "Edit while playing");
                });
                input.checkbox(&mut self.draft.large_text, "Large text");
            });
            ui.add_space(12.);
            ui.separator();
            ui.add_space(4.);
            ui.horizontal(|ui| {
                ui.strong("Permissions");
                ui.weak("Applies to all instances");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.draft.library.banks, "Preload rustel sample banks")
                        .on_hover_text("Downloads manifests and samples as needed");
                });
            });
            let spacing = ui.spacing().item_spacing.y;
            let stride = 28. + spacing;
            let rows = ((ui.available_height() - 38. + spacing) / stride).floor();
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            let mut action = None;
            ScrollArea::vertical()
                .id_salt("permissions")
                .max_height(rows * stride - spacing)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let library = &self.saved.library;
                    for request in &self.requests {
                        if !request.is_folder() {
                            let saved = allowed(library, request).then(|| request.target());
                            row(ui, p, request, saved, &mut action);
                        }
                    }
                    for (kind, path) in [
                        (Permission::ScriptFolder, &library.scripts),
                        (Permission::SampleFolder, &library.folder),
                    ] {
                        let requested = path.is_empty() && self.requests.contains(&kind);
                        row(ui, p, &kind, (!requested).then_some(path), &mut action);
                    }
                    for request in library
                        .origins
                        .split_whitespace()
                        .map(|s| Permission::Script(s.into()))
                        .chain(
                            library
                                .sources
                                .split_whitespace()
                                .map(|s| Permission::Samples(s.into())),
                        )
                    {
                        if !self.requests.contains(&request) {
                            row(ui, p, &request, Some(request.target()), &mut action);
                        }
                    }
                });
            if let Some((request, allow)) = action {
                request.change(&mut self.draft.library, allow);
            }
            self.apply();
            ui.add_space((ui.available_height() - 30.).max(4.));
            ui.horizontal(|ui| {
                if ui.button("Done").clicked() {
                    close = true;
                }
                if let Some(error) = &self.error {
                    ui.add(egui::Label::new(RichText::new(error).color(p.red)).truncate())
                        .on_hover_text(error);
                } else {
                    ui.weak("Blocked sources appear here. Only allow scripts you trust.");
                }
            });
        });
        close
    }
}

fn options<T: PartialEq>(ui: &mut Ui, label: &str, current: &mut T, values: [(T, &str); 3]) {
    ui.allocate_ui(egui::vec2(80., 28.), |ui| {
        ui.set_min_width(80.);
        ui.strong(label);
    });
    for (value, name) in values {
        if ui
            .add_sized([64., 28.], Button::selectable(*current == value, name))
            .clicked()
        {
            *current = value;
        }
    }
}

fn allowed(library: &Library, request: &Permission) -> bool {
    match request {
        Permission::Script(origin) => library.origins.split_whitespace().any(|v| v == origin),
        Permission::Samples(source) => library.sources.split_whitespace().any(|v| v == source),
        Permission::ScriptFolder => !library.scripts.is_empty(),
        Permission::SampleFolder => !library.folder.is_empty(),
    }
}

fn row(
    ui: &mut Ui,
    p: Palette,
    request: &Permission,
    saved: Option<&str>,
    action: &mut Option<(Permission, bool)>,
) {
    let kind = match request {
        Permission::Script(_) => "Script origin",
        Permission::Samples(_) => "Sample source",
        Permission::ScriptFolder => "Script folder",
        Permission::SampleFolder => "Sample folder",
    };
    let address = match saved {
        Some("") => "No folder selected",
        Some(path) => path,
        None => request.target(),
    };
    ui.push_id((kind, address), |ui| {
        ui.horizontal(|ui| {
            ui.allocate_ui(egui::vec2(104., 28.), |ui| {
                ui.set_min_width(104.);
                ui.label(RichText::new(kind).color(if saved.is_none() {
                    p.yellow
                } else {
                    p.muted
                }));
            });
            let folder = request.is_folder();
            let replace = folder && saved.is_some_and(|s| !s.is_empty());
            let width = ui.available_width() - if replace { 172. } else { 86. };
            ui.allocate_ui(egui::vec2(width, 28.), |ui| {
                ui.set_min_width(width);
                ui.add(egui::Label::new(RichText::new(address).monospace()).truncate())
                    .on_hover_text(address);
            });
            let choose = if folder { "Choose…" } else { "Allow" };
            if (folder || saved.is_none())
                && ui
                    .add_sized(
                        [78., 28.],
                        Button::new(RichText::new(choose).color(if saved.is_some() {
                            p.fg
                        } else {
                            p.bg
                        }))
                        .fill(if saved.is_some() {
                            p.panel
                        } else {
                            p.accent
                        }),
                    )
                    .clicked()
            {
                *action = Some((request.clone(), true));
            }
            if ((!folder && saved.is_some()) || replace)
                && ui.add_sized([78., 28.], Button::new("Remove")).clicked()
            {
                *action = Some((request.clone(), false));
            }
        })
    });
}

pub(super) fn samples(
    ui: &mut Ui,
    p: Palette,
    search: &mut String,
    sounds: &[(String, usize)],
    mut source: Option<&mut String>,
) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0, p.panel);
    ui.painter()
        .vline(rect.left(), rect.y_range(), (1., p.edge));
    Frame::NONE.inner_margin(10).show(ui, |ui| {
        ui.add(
            TextEdit::singleline(search)
                .align(Align2::LEFT_CENTER)
                .hint_text("Find samples")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(5.);
        let query = search.to_lowercase();
        let filtered: Vec<_> = sounds
            .iter()
            .filter(|(s, _)| s.to_lowercase().contains(&query))
            .collect();
        if filtered.is_empty() {
            ui.weak("No matches");
        }
        ScrollArea::vertical().show_rows(ui, 28., filtered.len(), |ui, rows| {
            for (name, count) in &filtered[rows] {
                ui.horizontal(|ui| {
                    if ui
                        .add_sized(
                            [ui.available_width() - 36., 28.],
                            Button::new(RichText::new(name).monospace()).truncate(),
                        )
                        .on_hover_text("Copy sound name")
                        .clicked()
                    {
                        ui.ctx().copy_text(name.clone());
                    }
                    if ui
                        .add_enabled(
                            source.is_some(),
                            Button::new(RichText::new("+").color(if source.is_some() {
                                p.fg
                            } else {
                                p.muted
                            }))
                            .min_size(egui::vec2(28., 28.)),
                        )
                        .on_hover_text(format!("Add a lane · {count} variants"))
                        .clicked()
                        && let Some(source) = source.as_deref_mut()
                    {
                        if !source.is_empty() && !source.ends_with('\n') {
                            source.push('\n');
                        }
                        if let Ok(literal) = serde_json::to_string(name) {
                            let _ = write!(source, "$: s({literal})");
                        }
                    }
                });
            }
        });
    });
}

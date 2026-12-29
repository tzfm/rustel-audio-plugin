mod library;

use std::sync::{Arc, LazyLock, atomic::Ordering};

use egui::{Button, ComboBox, Frame, Label, RichText, ScrollArea, Ui};

use nice_plug::prelude::{ParamSetter, PluginApi};

use super::{Palette, routing};
use crate::pattern::{Controls, Hydra, Monitor};
use crate::settings::{self, Events, Permission, Settings, Theme};
use library::Page;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    General,
    List(Page),
    Routing,
    Hydra,
    About,
    Licenses(usize),
}

pub(super) struct Preferences {
    tab: Tab,
    saved: Arc<Settings>,
    pub draft: Settings,
    error: Option<String>,
    requests: Vec<Permission>,
    retry: Option<Permission>,
    edit: Option<library::Edit>,
}

impl Preferences {
    fn observe(&mut self, controls: &Controls, monitor: &Monitor) {
        self.requests.clear();
        let bank = controls.bank.slots();
        let report = monitor.report.lock().expect("report");
        for (pattern, feedback) in bank.iter().zip(&report.slots) {
            if !feedback.requests.is_empty() && feedback.checked.matches(pattern) {
                for request in &feedback.requests {
                    if !self.requests.contains(request)
                        && (!self.draft.rejected.contains(request)
                            || self.retry.as_ref() == Some(request))
                    {
                        self.requests.push(request.clone());
                    }
                }
            }
        }
    }

    pub fn review(request: &Permission) -> Self {
        Self {
            tab: Tab::List(Page::of(request)),
            retry: Some(request.clone()),
            ..Self::new()
        }
    }

    pub fn approve(request: &Permission) -> Option<Self> {
        let mut prefs = Self::review(request);
        request.change(&mut prefs.draft, true);
        prefs.apply();
        prefs.error.is_some().then_some(prefs)
    }

    pub fn toggle_wrap() -> Option<Self> {
        let mut prefs = Self::new();
        prefs.draft.no_wrap = !prefs.draft.no_wrap;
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
        let saved = settings::reload();
        Self {
            draft: (*saved).clone(),
            saved,
            tab: Tab::General,
            error: None,
            requests: Vec::new(),
            edit: None,
            retry: None,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        controls: &Controls,
        monitor: &Monitor,
        setter: &ParamSetter<'_>,
        hydra_error: Option<&str>,
    ) {
        let current = settings::current();
        if !Arc::ptr_eq(&current, &self.saved) {
            *self = Self {
                tab: self.tab,
                ..Self::new()
            };
        }
        self.observe(controls, monitor);
        Frame::NONE.inner_margin(16).show(ui, |ui| {
            let previous = self.tab;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::General, "General");
                for (list, name) in [(Page::Samples, "Samples"), (Page::Imports, "Imports")] {
                    let tab = ui.selectable_value(&mut self.tab, Tab::List(list), name);
                    if self.requests.iter().any(|r| Page::of(r) == list) {
                        ui.painter().circle_filled(
                            tab.rect.right_top() + egui::vec2(-5., 6.),
                            2.,
                            p.yellow,
                        );
                        tab.accessible_name(format!("{name}, pending requests"))
                            .on_hover_text("Pending requests");
                    }
                }
                ui.selectable_value(&mut self.tab, Tab::Routing, "Routing");
                ui.selectable_value(&mut self.tab, Tab::Hydra, "Hydra");
                let about = matches!(self.tab, Tab::About | Tab::Licenses(_));
                if ui.selectable_label(about, "About").clicked() {
                    self.tab = Tab::About;
                }
            });
            if self.tab != previous {
                self.edit = None;
                self.retry = None;
            }
            ui.add_space(8.);
            let padding = egui::vec2(ui.spacing().button_padding.x, 0.);
            let body = ui.available_rect_before_wrap().shrink2(padding);
            let ui = &mut super::child(ui, body);
            if let Some(error) = &self.error {
                ui.add(Label::new(RichText::new(error).color(p.red)).truncate())
                    .on_hover_text(error);
            }
            if let Tab::Licenses(index) = &mut self.tab {
                if licenses(ui, index) {
                    self.tab = Tab::About;
                }
            } else if self.tab == Tab::About {
                if about(ui, p, setter.raw_context.plugin_api()) {
                    self.tab = Tab::Licenses(0);
                }
            } else if self.tab == Tab::Hydra {
                let current = controls.hydra();
                let mut view = current;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut view, Hydra::Collapsed, "Collapsed");
                    ui.selectable_value(&mut view, Hydra::Docked, "Docked");
                    ui.selectable_value(&mut view, Hydra::Floating, "Pop out");
                });
                if view != current {
                    controls.set_hydra(view);
                }
                let mut pinned = controls.hydra_pinned.load(Ordering::Relaxed);
                if ui
                    .add_enabled(
                        view == Hydra::Floating,
                        egui::Checkbox::new(&mut pinned, "Keep on top"),
                    )
                    .changed()
                {
                    controls.hydra_pinned.store(pinned, Ordering::Relaxed);
                }
                if let Some(error) = hydra_error {
                    ui.colored_label(p.red, error);
                }
            } else if self.tab == Tab::Routing {
                let routes = Arc::clone(
                    &monitor.report.lock().expect("report").slots[controls.slot()].routes,
                );
                let last = monitor.last_key.load(Ordering::Relaxed);
                routing::show(ui, p, &routes, &controls.keys, setter, last);
            } else if let Tab::List(list) = self.tab {
                if let Some(action) = library::show(
                    ui,
                    p,
                    list,
                    &self.requests,
                    &self.draft.library,
                    &mut self.edit,
                    &monitor.cache,
                ) {
                    match action.apply(&mut self.draft, &monitor.cache) {
                        Ok(()) => {
                            self.error = None;
                            self.edit = None;
                            self.retry = None;
                            self.apply();
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
            } else {
                ui.columns(2, |columns| {
                    let [display, input] = columns else { return };
                    display.horizontal(|ui| themes(ui, p, &mut self.draft.theme));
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
                    input.checkbox(&mut self.draft.vim, "Vim keys");
                    input
                        .checkbox(&mut self.draft.live_edit, "Edit while playing")
                        .on_hover_text(
                            "Apply valid edits after a short typing pause during playback.",
                        );
                });
                ui.horizontal_top(|ui| {
                    option_label(ui, "Code font");
                    ui.vertical(|ui| {
                        super::code::font::picker(
                            ui,
                            &mut self.draft.code_font,
                            self.draft.theme,
                            p,
                        );
                    });
                });
                self.apply();
            }
        });
    }
}

fn about(ui: &mut Ui, p: Palette, api: PluginApi) -> bool {
    let caption = |text: &str| RichText::new(text).size(11.5).color(p.muted);
    ui.add_space(4.);
    ui.spacing_mut().interact_size.y = 22.;
    ui.horizontal(|ui| {
        ui.label(caption("Made by"));
        super::logo::tzfm(ui);
        ui.label(caption("audio software and experiments"));
    });
    ui.horizontal(|ui| {
        ui.label(caption(&format!("rustel {api}")));
        ui.label(caption(concat!("v", env!("CARGO_PKG_VERSION"))));
        ui.add(Button::new(caption("Licenses").color(p.accent)).frame(false))
            .clicked()
    })
    .inner
}

fn licenses(ui: &mut Ui, index: &mut usize) -> bool {
    static NOTICES: LazyLock<Vec<(&str, &str)>> = LazyLock::new(|| {
        include_str!(concat!(env!("OUT_DIR"), "/LICENSE.txt"))
            .split("\n--- ")
            .map(|part| {
                part.split_once(" ---\n")
                    .unwrap_or((concat!("rustel / ", env!("CARGO_PKG_LICENSE")), part))
            })
            .collect()
    });
    let back = ui.horizontal(|ui| {
        let back = ui.button("Back").clicked();
        ComboBox::from_id_salt("license")
            .width(ui.available_width().min(440.))
            .truncate()
            .show_index(ui, index, NOTICES.len(), |i| NOTICES[i].0)
            .accessible_name("License or notice");
        back
    });
    ui.add_space(6.);
    ScrollArea::vertical()
        .id_salt(("notice", *index))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add(
                Label::new(NOTICES[*index].1.trim_matches(['\r', '\n']))
                    .wrap()
                    .selectable(true),
            );
        });
    back.inner
}

fn option_label(ui: &mut Ui, label: &str) {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(egui::vec2(80., 28.), layout, |ui| {
        ui.set_min_width(80.);
        ui.strong(label);
    });
}

fn themes(ui: &mut Ui, p: Palette, current: &mut Theme) {
    option_label(ui, "Theme");
    ui.spacing_mut().item_spacing.x = 2.;
    for (theme, name) in [
        (Theme::Dark, "Dark"),
        (Theme::Light, "Light"),
        (Theme::Dusk, "Dusk"),
        (Theme::Pine, "Pine"),
        (Theme::Ember, "Ember"),
        (Theme::Iris, "Iris"),
        (Theme::Parchment, "Parchment"),
    ] {
        let selected = *current == theme;
        let response = ui
            .add_sized([28., 28.], Button::new("").selected(selected).frame(false))
            .accessible_name(name)
            .on_hover_text(name);
        let center = response.rect.center();
        let swatch = Palette::new(theme);
        ui.painter()
            .circle(center, 9., swatch.panel, (1., swatch.edge));
        ui.painter().circle_filled(center, 4., swatch.accent);
        if selected || response.hovered() || response.has_focus() {
            let ring = if selected { p.accent } else { p.muted };
            ui.painter().circle_stroke(center, 12., (1.5, ring));
        }
        if response.clicked() {
            *current = theme;
        }
    }
}

fn options<T: PartialEq>(ui: &mut Ui, label: &str, current: &mut T, values: [(T, &str); 3]) {
    option_label(ui, label);
    for (value, name) in values {
        if ui
            .add_sized([64., 28.], Button::selectable(*current == value, name))
            .clicked()
        {
            *current = value;
        }
    }
}

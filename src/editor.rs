mod code;
mod hydra;
mod logo;
mod preferences;
mod routing;
mod samples;
mod strip;
mod tools;

use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use egui::{
    Align2, Button, Color32, ComboBox, FontId, Key, Label, Rect, Response, RichText, Stroke,
    TextEdit, Ui, UiBuilder, pos2, vec2,
};
use nice_plug::{
    context::gui::GuiContext,
    editor::{SizeConstraints, dpi::LogicalSize},
    prelude::*,
};
use nice_plug_egui::{
    self as gui, EguiEditor, EguiEditorState, Frame, NiceEguiApp, RepaintNotifier,
};

use crate::pattern::{Controls, Hydra, Monitor, Pattern};
use crate::settings::{self, Settings, Theme};
use code::{Code, Decor};
use preferences::Preferences;
use rustel_engine::{audio::MAX_ORBITS, transpiler::Language};
use tools::Tool;

#[derive(Clone, Copy)]
struct Palette {
    bg: Color32,
    panel: Color32,
    edge: Color32,
    fg: Color32,
    muted: Color32,
    accent: Color32,
    green: Color32,
    yellow: Color32,
    red: Color32,
    blue: Color32,
    purple: Color32,
}

impl Palette {
    fn new(theme: Theme) -> Self {
        let colors = match theme {
            Theme::Dark => [
                0x121419, 0x1b1e26, 0x323844, 0xe2e7ef, 0x949eb1, 0x72b3bf, 0x70d98b, 0xffca55,
                0xff7979, 0x8caef3, 0xd986ff,
            ],
            Theme::Light => [
                0xffffff, 0xf3f5f8, 0xcbd2da, 0x1f2328, 0x59636e, 0x0861c1, 0x116329, 0xa75b06,
                0xcf222e, 0x0550ae, 0x8250df,
            ],
            Theme::Dusk => [
                0x1d1927, 0x272232, 0x423951, 0xefe9fa, 0xb0a3c6, 0xffac80, 0x9dd9c0, 0xffdc91,
                0xff808f, 0xb7afff, 0xef9bce,
            ],
            Theme::Pine => [
                0x0e1917, 0x162320, 0x30433e, 0xe1efe9, 0x9ab4a9, 0x62e2bf, 0xa2dc92, 0xf3cf75,
                0xff847f, 0x8ec9fa, 0xd3adf5,
            ],
            Theme::Ember => [
                0x1c1716, 0x261f1c, 0x463834, 0xf3e7df, 0xbba89d, 0xff964f, 0xb8da91, 0xffdb88,
                0xff7a84, 0x99c9eb, 0xe5aee5,
            ],
            Theme::Iris => [
                0x101322, 0x191d31, 0x333b55, 0xe7eaff, 0xa5accb, 0xb1a2ff, 0x7be2c8, 0xffcf8e,
                0xff849e, 0x80c6ff, 0xe599d9,
            ],
            Theme::Parchment => [
                0xfbf6e9, 0xf0e9da, 0xcec6b5, 0x292823, 0x665f52, 0x864039, 0x28633e, 0x8d570d,
                0xa62638, 0x24567f, 0x784477,
            ],
        };
        let [
            bg,
            panel,
            edge,
            fg,
            muted,
            accent,
            green,
            yellow,
            red,
            blue,
            purple,
        ] = colors.map(|rgb: u32| {
            let [_, r, g, b] = rgb.to_be_bytes();
            Color32::from_rgb(r, g, b)
        });
        Self {
            bg,
            panel,
            edge,
            fg,
            muted,
            accent,
            green,
            yellow,
            red,
            blue,
            purple,
        }
    }

    fn apply(self, ui: &mut Ui) {
        if ui.visuals().panel_fill == self.panel && ui.style().animation_time == 0. {
            return;
        }
        ui.style_mut().animation_time = 0.;
        let visuals = ui.visuals_mut();
        *visuals = if self.bg.intensity() < self.fg.intensity() {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.disabled_alpha = 1.;
        visuals.override_text_color = Some(self.fg);
        visuals.weak_text_color = Some(self.muted);
        visuals.panel_fill = self.panel;
        visuals.window_fill = self.panel;
        visuals.extreme_bg_color = self.bg;
        visuals.popup_shadow = egui::Shadow::NONE;
        visuals.window_shadow = egui::Shadow::NONE;
        visuals.window_stroke = Stroke::new(1., self.edge);
        visuals.window_corner_radius = 3.into();
        visuals.selection.bg_fill = self.panel.lerp_to_gamma(self.accent, 0.26);
        visuals.selection.stroke = Stroke::new(1., self.accent);
        let w = &mut visuals.widgets;
        for style in [
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
            &mut w.noninteractive,
        ] {
            style.corner_radius = 3.into();
            style.fg_stroke = Stroke::new(1., self.fg);
            style.bg_stroke = Stroke::new(1., self.edge);
            style.bg_fill = self.bg;
            style.weak_bg_fill = self.bg;
            style.expansion = 0.;
        }
        w.hovered.weak_bg_fill = self.edge;
        w.hovered.bg_stroke.color = self.accent;
        w.active.bg_stroke.color = self.accent;
        ui.spacing_mut().interact_size.y = 28.;
        ui.ctx().set_global_style(Arc::clone(ui.style()));
    }
}

pub(super) struct Panel {
    controls: Arc<Controls>,
    monitor: Arc<Monitor>,
    host: Option<GuiContext>,
    code: Code,
    logo: logo::Logo,
    levels: [f32; 2],
    orbits: [f32; MAX_ORBITS],
    samples: bool,
    browser: samples::Browser,
    preferences: Option<Preferences>,
    rename: Option<usize>,
    track: TrackInfo,
    hydra: hydra::Display,
}

pub(super) fn create(controls: Arc<Controls>, monitor: Arc<Monitor>) -> Option<EguiEditor<Panel>> {
    let hint = ResizeHint {
        size_constraints: SizeConstraints::min_logical_size(LogicalSize::new(
            hydra::MIN_WIDTH,
            440.,
        )),
        ..ResizeHint::RESIZABLE
    };
    gui::create_egui_editor(
        EguiEditorState::from_size(LogicalSize::new(877., 464.), 1.),
        RepaintNotifier::new(),
        gui::EguiNiceSettings::default().with_resize_hint(hint),
        Panel {
            controls,
            monitor,
            host: None,
            code: Code::default(),
            logo: logo::Logo::default(),
            levels: [0.; 2],
            orbits: [0.; MAX_ORBITS],
            samples: false,
            browser: samples::Browser::default(),
            preferences: None,
            rename: None,
            track: TrackInfo::default(),
            hydra: hydra::Display::default(),
        },
    )
}

struct EditorSession {
    controls: Arc<Controls>,
    monitor: Arc<Monitor>,
}

impl Drop for EditorSession {
    fn drop(&mut self) {
        if self.controls.hydra() != Hydra::Floating {
            self.monitor.visuals.hide();
        }
        self.monitor.preview.cancel();
        self.monitor.cancel_preview();
        self.monitor.visuals.set_editor_open(false);
    }
}

impl NiceEguiApp for Panel {
    fn track_info_changed(&mut self, info: TrackInfo) {
        self.track = info;
    }

    fn build(
        &mut self,
        ctx: egui::Context,
        host: GuiContext,
        _: &mut Frame,
    ) -> Result<(), gui::baseview::HandlerError> {
        let session = Arc::new(EditorSession {
            controls: Arc::clone(&self.controls),
            monitor: Arc::clone(&self.monitor),
        });
        ctx.data_mut(|data| data.insert_temp(egui::Id::NULL, session));
        self.monitor.visuals.set_editor_open(true);
        settings::reload();
        self.logo.reset(&self.monitor.visuals);
        self.hydra.clear_texture();
        self.preferences = None;
        self.rename = None;
        self.host = Some(host);
        Ok(())
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut Frame) {
        let transport_pressed = strip::shortcut(ui);
        let settings = settings::current();
        let p = Palette::new(
            self.preferences
                .as_ref()
                .map_or(settings.theme, |prefs| prefs.draft.theme),
        );
        p.apply(ui);
        ui.painter().rect_filled(ui.max_rect(), 0, p.panel);
        let (rect, header) = self.hydra.panel(ui, p, &self.controls, &self.monitor);
        let top = header.bottom();
        let bottom = rect.bottom() - header.height();
        let painter = ui.painter();
        painter.rect_filled(rect.with_min_y(top).with_max_y(bottom), 0, p.bg);
        for y in [top, bottom] {
            painter.hline(rect.x_range(), y, (1., p.edge));
        }
        let running = self.monitor.running.load(Ordering::Relaxed);
        let locked = running && !settings.live_edit;
        let browsing = self.samples && self.preferences.is_none();
        let (slot, tool) = self.header(&mut child(ui, header), p, locked, running, &settings);
        let Some(host) = &self.host else { return };
        let setter = host.param_setter();
        strip::show(
            &mut child(ui, rect.with_min_y(bottom)),
            p,
            &self.controls,
            &setter,
            &self.monitor,
            transport_pressed,
            &mut self.levels,
        );
        let body = rect.with_min_y(top + 1.).with_max_y(bottom - 1.);
        let mut page = child(ui, body);
        if let Some(prefs) = &mut self.preferences {
            prefs.show(
                &mut page,
                p,
                &self.controls,
                &self.monitor,
                &setter,
                self.hydra.error.as_deref(),
            );
        } else {
            self.pattern(&mut page, p, &settings, running, locked, (slot, tool));
            if tool == Some(Tool::Wrap) {
                self.preferences = Preferences::toggle_wrap();
            }
        }
        self.hydra
            .sync(self.track.name(), &self.controls, &self.monitor);
        if browsing && (!self.samples || self.preferences.is_some()) {
            self.monitor.preview.cancel();
        }
        let active = running || self.monitor.tailing() || self.levels.iter().any(|&v| v > 0.001);
        ui.ctx()
            .request_repaint_after(Duration::from_millis(if active { 16 } else { 150 }));
    }
}

impl Panel {
    fn header(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        locked: bool,
        running: bool,
        settings: &Settings,
    ) -> (usize, Option<Tool>) {
        ui.spacing_mut().interact_size.y = 30.;
        let rect = ui.max_rect();
        let x = rect.left();
        let y = rect.center().y;
        let right = rect.right();
        self.logo.paint(ui, p, &self.monitor.visuals, running);
        let area =
            |start: f32, width: f32| Rect::from_min_size(pos2(start, y - 15.), vec2(width, 30.));
        let slot = self.controls.slot();
        let mut next = slot;
        let mut bank = self.controls.bank.slots();
        let page_width = 40.;
        let page_step = page_width + 8.;
        let nav = right - 18. - page_width - 2. * page_step;
        let start = x + 148.;
        let group = area(start, (nav - start - 155.).min(350.));
        ui.painter()
            .rect(group, 3, p.bg, (1., p.edge), egui::StrokeKind::Inside);
        let inner = group.shrink(1.);
        let action_x = inner.right() - 90.;
        let selector = inner.with_max_x(action_x);
        let mut select = child(ui, selector);
        select.spacing_mut().interact_size.y = selector.height();
        select.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
        if !locked && self.rename == Some(slot) {
            let response = select.place(
                selector,
                TextEdit::singleline(&mut bank[slot].name)
                    .font(FontId::monospace(13.))
                    .align(Align2::LEFT_CENTER)
                    .char_limit(28)
                    .hint_text("Pattern name")
                    .desired_width(selector.width()),
            );
            if response.lost_focus()
                || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape))
            {
                self.rename = None;
            } else {
                response.request_focus();
            }
        } else {
            self.rename = None;
            ComboBox::from_id_salt("pattern")
                .width(selector.width())
                .height(372.)
                .truncate()
                .selected_text(RichText::new(title(slot, &bank[slot])).monospace())
                .show_ui(&mut select, |ui| {
                    ui.spacing_mut().interact_size.y = 20.;
                    ui.spacing_mut().item_spacing.y = 2.;
                    for (i, pattern) in bank.iter().enumerate() {
                        if ui
                            .selectable_value(
                                &mut next,
                                i,
                                RichText::new(title(i, pattern)).monospace(),
                            )
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
        }
        let free = bank
            .iter()
            .position(|pattern| pattern.name.is_empty() && pattern.source.is_empty());
        let mut actions = child(ui, inner.with_min_x(action_x));
        actions.spacing_mut().interact_size.y = inner.height();
        if locked {
            actions.disable();
        }
        let painter = ui.painter();
        let mut action = |i: f32, title: &str, enabled: bool| {
            let rect = area(action_x + i * 30., 30.).shrink2(vec2(0., 1.));
            painter.vline(rect.left(), y - 8.0..=y + 8., (1., p.edge));
            let mut part = child(&mut actions, rect);
            if !enabled {
                part.disable();
            }
            let response = part
                .place(rect, Button::new("").frame(false).min_size(rect.size()))
                .accessible_name(title);
            if response.hovered() || response.has_focus() {
                painter.rect_filled(rect.shrink(1.), 2, p.edge);
            }
            response
        };
        let new_pattern = action(0., "New pattern", free.is_some());
        let center = new_pattern.rect.center();
        let stroke = (1.5, if new_pattern.enabled() { p.fg } else { p.muted });
        painter.hline(center.x - 5.0..=center.x + 5., center.y, stroke);
        painter.vline(center.x, center.y - 5.0..=center.y + 5., stroke);
        if new_pattern.on_hover_text("New pattern").clicked()
            && let Some(index) = free
        {
            next = index;
            bank[next].name = format!("Pattern {:02}", next + 1);
            self.rename = Some(next);
        }
        let pencil = action(1., "Rename pattern", true).on_hover_text("Rename pattern");
        let ink = if locked { p.muted } else { p.fg };
        let c = pencil.rect.center();
        let outline = [(-6., 6.), (-5., 2.5), (3.5, -6.), (6., -3.5), (-2.5, 5.)];
        painter.add(egui::Shape::closed_line(
            outline.map(|(x, y)| c + vec2(x, y)).to_vec(),
            (1.3, ink),
        ));
        painter.line_segment([c + vec2(1.5, -4.), c + vec2(4., -1.5)], (1.3, ink));
        if pencil.clicked() {
            self.rename = Some(slot);
        }
        let menu = action(2., "Pattern actions", true);
        for dx in [-5., 0., 5.] {
            ui.painter()
                .circle_filled(menu.rect.center() + vec2(dx, 0.), 1.5, ink);
        }
        egui::Popup::menu(&menu).show(|ui| {
            if locked {
                ui.close();
                return;
            }
            if ui
                .add_enabled(free.is_some(), Button::new("Duplicate pattern"))
                .clicked()
                && let Some(index) = free
            {
                next = index;
                bank[next] = Pattern {
                    name: format!("{} copy", bank[slot].name),
                    language: bank[slot].language,
                    source: bank[slot].source.clone(),
                    playing_language: bank[slot].playing_language,
                    playing: Arc::clone(&bank[slot].playing),
                };
                ui.close();
            }
            ui.menu_button("Clear pattern", |ui| {
                if ui.button("Clear this slot").clicked() {
                    bank[slot] = Pattern::default();
                    ui.close();
                }
            });
        });
        let tool = if self.preferences.is_none() {
            tools::show(
                ui,
                area(group.right(), nav - group.right()),
                p,
                &bank[slot],
                locked,
                settings,
            )
        } else {
            None
        };
        drop(bank);
        if next != slot
            && let Some(host) = &self.host
        {
            set(
                &host.param_setter(),
                &self.controls.pattern,
                next as i32 + 1,
            );
        }
        let mut page =
            |index: f32, name: &str, active: bool, icon: fn(&egui::Painter, egui::Pos2, Stroke)| {
                let rect = area(nav + index * page_step, page_width);
                let response = button(ui, rect, "", active, p)
                    .accessible_name(name)
                    .on_hover_text(name);
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect.expand(2.),
                        4,
                        (1., p.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                let ink = if active { p.bg } else { p.fg };
                icon(ui.painter(), rect.center(), Stroke::new(1.5, ink));
                response.clicked()
            };
        let editing = self.preferences.is_none() && !self.samples;
        let browsing = self.preferences.is_none() && self.samples;
        if page(0., "Code editor", editing, code_icon) {
            self.preferences = None;
            self.samples = false;
            self.code.request_focus();
        }
        if page(1., "Samples", browsing, samples_icon) {
            self.samples = self.preferences.take().is_some() || !self.samples;
        }
        if page(2., "Settings", self.preferences.is_some(), settings_icon) {
            self.preferences = if self.preferences.is_some() {
                None
            } else {
                Some(Preferences::new())
            };
        }
        (slot, tool)
    }

    fn pattern(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        settings: &Settings,
        running: bool,
        locked: bool,
        (slot, tool): (usize, Option<Tool>),
    ) {
        let mut bank = self.controls.bank.slots();
        let pattern = &mut bank[slot];
        let report = self.monitor.report.lock().expect("report");
        let mut rect = ui.max_rect();
        let feedback = &report.slots[slot];
        let line = rect.bottom() - 26.;
        if strip::orbits(
            &mut child(ui, rect.with_min_y(line)),
            p,
            &self.monitor,
            &feedback.routes.orbits,
            &mut self.orbits,
        ) {
            rect.set_bottom(line);
        }
        if self.samples {
            let split = rect.right() - 294.;
            self.browser.show(
                &mut child(ui, rect.with_min_x(split)),
                p,
                &report,
                &self.monitor,
                pattern.language,
                (!locked && pattern.language != Language::SuperCollider)
                    .then_some((&mut pattern.source, slot)),
            );
            rect.set_right(split - 1.);
        }
        let status = rect.bottom() - 32.;
        let footer = rect.with_min_y(status);
        let right = rect.right()
            - if locked {
                42.
            } else if settings.vim {
                94.
            } else {
                14.
            };
        let selector =
            Rect::from_center_size(pos2(right - 62., footer.center().y), vec2(124., 24.));
        language_menu(ui, selector, slot, &mut pattern.language, locked, p);
        let checked = feedback.checked.matches(pattern);
        let decor = Decor {
            tool,
            language: pattern.language,
            events: if running && checked && feedback.error.is_none() {
                &feedback.highlights
            } else {
                &[]
            },
            cycle: self.monitor.position(),
            cps: self.monitor.tempo() / 240.,
            error: feedback.range.as_ref().filter(|_| checked),
            settings,
        };
        let mut read_only;
        let source: &mut dyn egui::TextBuffer = if locked {
            read_only = pattern.source.as_str();
            &mut read_only
        } else {
            &mut pattern.source
        };
        let changed = self.code.show(
            &mut child(ui, rect.with_max_y(status)),
            source,
            slot,
            p,
            &decor,
        );
        if !locked
            && !pattern.source.is_empty()
            && pattern.name.is_empty()
            && self.rename != Some(slot)
        {
            pattern.name = format!("Pattern {:02}", slot + 1);
        }
        let mut pending = feedback
            .requests
            .iter()
            .filter(|r| !settings.rejected.contains(r));
        let first = pending.next();
        let more = pending.count();
        let request = first
            .or_else(|| feedback.requests.first())
            .filter(|_| checked && !changed);
        let prompt;
        let (color, text) = if let Some(error) = &report.failure {
            (p.red, error.as_str())
        } else if !checked || (changed && !locked) {
            (p.muted, "")
        } else if let Some(request) = request {
            prompt = if first.is_none() {
                format!("Blocked · {}", request.target())
            } else if more > 0 {
                format!("{} permissions requested", more + 1)
            } else {
                match request {
                    settings::Permission::Script(origin) => format!("Script domain · {origin}"),
                    settings::Permission::Samples(rule) => format!("Sample source · {rule}"),
                    settings::Permission::Orchestra(origin) => {
                        format!("Orchestra domain · {origin}")
                    }
                    _ => request.target().into(),
                }
            };
            (p.yellow, prompt.as_str())
        } else if feedback.loading {
            (p.muted, "Loading samples…")
        } else if let Some(error) = &feedback.error {
            (p.red, error.as_str())
        } else if pattern.source.is_empty() {
            (p.muted, "Paste a pattern to begin")
        } else if running {
            (p.green, "Playing")
        } else if self.monitor.tailing() {
            (p.accent, "Tail")
        } else if self.monitor.host_active() {
            let status = if self.controls.play.value() {
                "Stopped"
            } else {
                "Play/Stop is off in the DAW"
            };
            (p.muted, status)
        } else {
            (p.green, "Ready")
        };
        let y = footer.center().y;
        let painter = ui.painter();
        painter.hline(footer.x_range(), status, (1., p.edge));
        painter.circle_filled(pos2(rect.left() + 18., y), 3.2, color);
        if locked {
            let center = pos2(rect.right() - 21., y);
            let response = ui
                .interact(
                    Rect::from_center_size(center, vec2(30., 28.)),
                    ui.scope_id().with("lock"),
                    egui::Sense::click(),
                )
                .accessible_name("Playback lock settings")
                .on_hover_text(
                    "Editing is locked during playback. Open Settings to enable live editing.",
                );
            let color = if response.hovered() || response.has_focus() {
                p.accent
            } else {
                p.muted
            };
            painter.rect_stroke(
                Rect::from_center_size(center - vec2(0., 3.), vec2(7., 9.)),
                3,
                (1.4, color),
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(
                Rect::from_center_size(center + vec2(0., 2.5), vec2(11., 8.)),
                2,
                color,
            );
            painter.circle_filled(center + vec2(0., 2.5), 1.1, p.bg);
            if response.clicked() {
                self.preferences = Some(Preferences::new());
            }
        } else if settings.vim {
            painter.text(
                pos2(rect.right() - 14., y),
                Align2::RIGHT_CENTER,
                self.code.mode(),
                FontId::monospace(11.),
                p.accent,
            );
        }
        let mut label = footer
            .with_min_x(rect.left() + 30.)
            .with_max_x(selector.left() - 8.);
        if let Some(request) = request {
            let review = first.is_none()
                || matches!(
                    request,
                    settings::Permission::Csound { .. } | settings::Permission::Orchestra(_)
                )
                || more > 0
                || text.chars().count() as f32 * 8. > label.width() - 102.;
            let action = if review {
                "Review"
            } else if request.is_folder() {
                "Choose…"
            } else {
                "Approve"
            };
            let r = Rect::from_center_size(pos2(label.right() - 38., y), vec2(76., 24.));
            label.set_right(r.left() - 8.);
            if button(ui, r, action, true, p)
                .on_hover_text("Permissions apply to all instances. Only allow sources you trust.")
                .clicked()
            {
                let request = request.clone();
                drop(report);
                drop(bank);
                self.preferences = if review {
                    Some(Preferences::review(&request))
                } else {
                    Preferences::approve(&request)
                };
                return;
            }
        }
        if text.is_empty() {
            return;
        }
        let message =
            RichText::new(text)
                .size(13.)
                .color(if color == p.red { color } else { p.muted });
        child(ui, label).with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(Label::new(message).truncate()).on_hover_text(text);
        });
    }
}

fn language_menu(
    ui: &mut Ui,
    rect: Rect,
    slot: usize,
    language: &mut Language,
    locked: bool,
    p: Palette,
) {
    let mut select = child(ui, rect);
    select.spacing_mut().interact_size.y = rect.height();
    if locked {
        select.disable();
    }
    ComboBox::from_id_salt(("language", slot))
        .width(rect.width())
        .selected_text(RichText::new(language.label()).size(13.).color(if locked {
            p.muted
        } else {
            p.fg
        }))
        .show_ui(&mut select, |ui| {
            if locked {
                ui.close();
                return;
            }
            for choice in Language::ALL {
                if ui
                    .selectable_value(language, choice, choice.label())
                    .clicked()
                {
                    ui.close();
                }
            }
        })
        .response
        .accessible_name("Pattern language")
        .on_hover_ui(|ui| {
            ui.label(format!("Pattern language (.{})", language.extension()));
        });
}

fn code_icon(painter: &egui::Painter, center: egui::Pos2, stroke: Stroke) {
    for side in [-1., 1.] {
        let tip = center + vec2(side * 9., 0.);
        for dy in [-4., 4.] {
            let end = center + vec2(side * 5., dy);
            painter.line_segment([end, tip], stroke);
        }
    }
    let slash = vec2(2., -6.);
    painter.line_segment([center - slash, center + slash], stroke);
}

fn samples_icon(painter: &egui::Painter, center: egui::Pos2, stroke: Stroke) {
    for (i, height) in [1.5, 4., 7., 3., 5.5, 3., 1.5].into_iter().enumerate() {
        let x = center.x + (i as f32 - 3.) * 3.;
        painter.vline(x, center.y - height..=center.y + height, stroke);
    }
}

fn settings_icon(painter: &egui::Painter, center: egui::Pos2, stroke: Stroke) {
    let mut outline = Vec::with_capacity(24);
    for i in 0..6 {
        let across = egui::Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_3);
        let radial = vec2(across.y, -across.x);
        let root = center + radial * 5.5;
        let tip = center + radial * 7.5;
        outline.extend([
            root - across * 2.,
            tip - across * 1.4,
            tip + across * 1.4,
            root + across * 2.,
        ]);
    }
    painter.add(egui::Shape::closed_line(outline, stroke));
    painter.circle_stroke(center, 2.4, stroke);
}

fn title(slot: usize, pattern: &Pattern) -> String {
    let name = if pattern.name.is_empty() {
        "Empty"
    } else {
        &pattern.name
    };
    format!("{:02}   {name}", slot + 1)
}

fn child(ui: &mut Ui, rect: Rect) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    child.shrink_clip_rect(rect);
    child
}

fn set<P: Param>(setter: &ParamSetter<'_>, param: &P, value: P::Plain) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

fn button(ui: &mut Ui, rect: Rect, text: &str, selected: bool, p: Palette) -> Response {
    let mut button = Button::new(RichText::new(text).size(13.).color(if !ui.is_enabled() {
        p.muted
    } else if selected {
        p.bg
    } else {
        p.fg
    }))
    .min_size(rect.size());
    if selected {
        button = button.fill(p.accent);
    }
    ui.place(rect, button)
}

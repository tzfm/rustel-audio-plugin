use std::sync::atomic::Ordering;

use egui::{
    Align2, Color32, DragValue, FontId, Key, Rect, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo,
    pos2, vec2,
};
use nice_plug::prelude::*;
use rustel_engine::audio::MAX_ORBITS;

use super::{Palette, button, set};
use crate::pattern::{Controls, Monitor};

pub(super) fn orbits(
    ui: &mut Ui,
    p: Palette,
    monitor: &Monitor,
    assigned: &[Option<String>; MAX_ORBITS],
    levels: &mut [f32; MAX_ORBITS],
) -> bool {
    for (i, level) in levels.iter_mut().enumerate() {
        let peak = f32::from_bits(monitor.orbits[i].swap(0, Ordering::Relaxed));
        *level = if assigned[i].is_some() {
            peak.max(*level * 0.86)
        } else {
            0.
        };
    }
    let count = assigned.iter().flatten().count();
    if count == 0 {
        return false;
    }
    let rect = ui.max_rect();
    let y = rect.center().y;
    let painter = ui.painter();
    painter.hline(rect.x_range(), rect.top(), (1., p.edge));
    painter.text(
        pos2(rect.left() + 18., y),
        Align2::LEFT_CENTER,
        "ORBITS",
        FontId::monospace(10.),
        p.muted,
    );
    let step = ((rect.width() - 78.) / count as f32).min(92.).floor();
    let cells = ((step - 23.) / 5.).max(2.) as usize;
    let mut x = rect.left() + 77.;
    for (i, level) in levels.iter().enumerate() {
        if assigned[i].is_none() {
            continue;
        }
        let db = 20. * level.log10();
        let color = if db >= -1. {
            p.red
        } else if db >= -6. {
            p.yellow
        } else {
            p.green
        };
        painter.text(
            pos2(x + 4., y),
            Align2::RIGHT_CENTER,
            i,
            FontId::monospace(10.),
            p.accent,
        );
        for j in 0..cells {
            let threshold = -48. + 45. * j as f32 / (cells - 1) as f32;
            let cell = Rect::from_center_size(pos2(x + 10. + j as f32 * 5., y), vec2(3., 8.));
            painter.rect_filled(cell, 1, if db >= threshold { color } else { p.edge });
        }
        x += step;
    }
    true
}

pub(super) fn show(
    ui: &mut Ui,
    p: Palette,
    params: &Controls,
    setter: &ParamSetter<'_>,
    monitor: &Monitor,
    transport_pressed: bool,
    levels: &mut [f32; 2],
) {
    let rect = ui.max_rect();
    let y = rect.center().y;
    let x = rect.left() + 18.;
    let right = rect.right() - 18.;
    let synced = params.sync.value();
    let sync_button = button(
        ui,
        Rect::from_center_size(pos2(x + 29., y), vec2(58., 30.)),
        if synced { "HOST" } else { "SYNC" },
        synced,
        p,
    );
    if sync_button
        .on_hover_text(if synced {
            "Following the DAW tempo. Click for manual BPM."
        } else {
            "Follow the DAW tempo"
        })
        .clicked()
    {
        set(setter, &params.sync, !synced);
    }
    let mut tempo = params.tempo.value();
    let tempo_rect = Rect::from_center_size(pos2(x + 102., y), vec2(72., 30.));
    if synced {
        ui.painter().text(
            tempo_rect.center(),
            Align2::CENTER_CENTER,
            format!("{:.1}", monitor.tempo()),
            FontId::monospace(18.),
            p.accent,
        );
    } else {
        let response = ui.place(
            tempo_rect,
            DragValue::new(&mut tempo)
                .range(20.0..=400.0)
                .speed(0.2)
                .fixed_decimals(1),
        );
        if response.drag_started() {
            setter.begin_set_parameter(&params.tempo);
        }
        if response.changed() {
            if response.dragged() {
                setter.set_parameter(&params.tempo, tempo);
            } else {
                set(setter, &params.tempo, tempo);
            }
        }
        if response.drag_stopped() {
            setter.end_set_parameter(&params.tempo);
        }
    }
    ui.painter().text(
        pos2(x + 144., y),
        Align2::LEFT_CENTER,
        "BPM",
        FontId::monospace(11.),
        if synced { p.accent } else { p.muted },
    );
    let width = (rect.width() - 670.).clamp(96., 132.);
    let meter = right - width;
    for xx in [x + 185., meter - 222.] {
        ui.painter().vline(xx, y - 15.0..=y + 15., (1., p.edge));
    }
    transport(
        ui,
        pos2(x + 218., y),
        params,
        setter,
        monitor,
        transport_pressed,
        p,
    );
    let start = x + 248.;
    let end = meter - 242.;
    let cycle = monitor.position();
    let running = monitor.running.load(Ordering::Relaxed);
    let painter = ui.painter();
    painter.text(
        pos2(start, y - 8.),
        Align2::LEFT_CENTER,
        "CYCLE",
        FontId::monospace(11.),
        p.muted,
    );
    painter.text(
        pos2(end, y - 8.),
        Align2::RIGHT_CENTER,
        format!("{cycle:.2}"),
        FontId::monospace(14.),
        p.fg,
    );
    let step = (end - start) / 16.;
    for i in 0..16 {
        let xx = start + i as f32 * step;
        let color = if running && i == (cycle.rem_euclid(1.) * 16.) as usize {
            p.accent
        } else if i % 4 == 0 {
            p.muted
        } else {
            p.edge
        };
        painter.rect_filled(
            Rect::from_min_size(pos2(xx, y + 5.), vec2(step - 2., 9.)),
            1,
            color,
        );
    }

    knob(ui, pos2(meter - 188., y), &params.tail, setter, p);
    knob(ui, pos2(meter - 88., y), &params.gain, setter, p);
    for (i, level) in levels.iter_mut().enumerate() {
        let peak = f32::from_bits(monitor.peaks[i].swap(0, Ordering::Relaxed));
        *level = peak.max(*level * 0.85);
        let yy = y - 14. + i as f32 * 9.;
        let bar = Rect::from_min_size(pos2(meter, yy), vec2(width, 6.));
        let painter = ui.painter();
        painter.rect_filled(bar, 1, p.bg);
        let amount = ((20. * level.log10() + 48.) / 54.).clamp(0., 1.);
        let color = if *level > 1. { p.red } else { p.green };
        painter.rect_filled(
            Rect::from_min_size(bar.min, vec2(width * amount, 6.)),
            1,
            color,
        );
    }
    for (offset, label) in [(0., "-48"), (0.44, "-24"), (0.89, "0")] {
        ui.painter().text(
            pos2(meter + offset * width, y + 10.),
            Align2::LEFT_CENTER,
            label,
            FontId::monospace(10.),
            p.muted,
        );
    }
}

const TRANSPORT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Enter);

pub(super) fn shortcut(ui: &Ui) -> bool {
    ui.input_mut(|input| {
        let mut pressed = false;
        input.events.retain(|event| {
            if let egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                repeat,
                ..
            } = event
                && *key == TRANSPORT.logical_key
                && modifiers.matches_exact(TRANSPORT.modifiers)
            {
                pressed |= !repeat;
                return false;
            }
            true
        });
        pressed
    })
}

fn transport(
    ui: &mut Ui,
    center: egui::Pos2,
    params: &Controls,
    setter: &ParamSetter<'_>,
    monitor: &Monitor,
    pressed: bool,
    p: Palette,
) {
    let tailing = monitor.tailing();
    let host = monitor.host_active();
    let available = tailing || host || monitor.can_preview();
    let playing = if host {
        params.play.value()
    } else {
        monitor.previewing()
    };
    let name = if tailing {
        "Cut tail"
    } else {
        match (host, playing) {
            (true, true) => "Stop pattern",
            (true, false) => "Play pattern",
            (false, true) => "Stop preview",
            (false, false) => "Preview pattern",
        }
    };
    let rect = Rect::from_center_size(center, Vec2::splat(32.));
    let mut area = super::child(ui, rect);
    if !available {
        area.disable();
    }
    let response = area
        .place(
            rect,
            egui::Button::new("").frame(false).min_size(rect.size()),
        )
        .accessible_name(name);
    let active = response.hovered() || response.has_focus();
    let stop = playing || tailing;
    let color = if stop && !ui.visuals().dark_mode {
        Color32::from_rgb(0xbd, 0x4d, 0x0a)
    } else if stop {
        Color32::from_rgb(0xff, 0x93, 0x51)
    } else if available {
        p.accent
    } else {
        p.edge
    };
    let painter = ui.painter();
    painter.circle_filled(center, 15., p.bg);
    painter.circle_stroke(
        center,
        15.,
        (1., if active || tailing { color } else { p.edge }),
    );
    if stop {
        painter.rect_filled(Rect::from_center_size(center, Vec2::splat(10.)), 1, color);
    } else {
        painter.add(Shape::convex_polygon(
            vec![
                center + vec2(-3.5, -6.),
                center + vec2(6.5, 0.),
                center + vec2(-3.5, 6.),
            ],
            color,
            Stroke::NONE,
        ));
    }

    if available && (pressed || response.clicked()) {
        if tailing {
            monitor.cut_tail();
        } else if host {
            set(setter, &params.play, !playing);
        } else {
            monitor.toggle_preview();
        }
    }
    response
        .on_hover_ui(|ui| {
            ui.label(format!("{name}  {}", ui.ctx().format_shortcut(&TRANSPORT)));
        })
        .on_disabled_hover_text("Playback unavailable");
}

fn knob(ui: &mut Ui, center: egui::Pos2, param: &FloatParam, setter: &ParamSetter<'_>, p: Palette) {
    let response = ui.interact(
        Rect::from_center_size(center, Vec2::splat(40.)),
        ui.scope_id().with(param.name()),
        Sense::click_and_drag(),
    );
    let current = param.unmodulated_normalized_value();
    response.widget_info(|| {
        WidgetInfo::slider(ui.is_enabled(), f64::from(param.value()), param.name())
    });
    if response.drag_started() {
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        let speed = if ui.input(|i| i.modifiers.shift) {
            0.001
        } else {
            0.006
        };
        setter.set_parameter_normalized(
            param,
            (current - response.drag_delta().y * speed).clamp(0., 1.),
        );
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if response.double_clicked() {
        set(setter, param, param.default_plain_value());
    }
    if response.has_focus() {
        let step = ui.input(|i| {
            i32::from(i.key_pressed(Key::ArrowUp)) - i32::from(i.key_pressed(Key::ArrowDown))
        });
        if step != 0 {
            set(
                setter,
                param,
                param.preview_plain((current + step as f32 * 0.01).clamp(0., 1.)),
            );
        }
    }
    let painter = ui.painter();
    let point = |t: f32| Vec2::angled(std::f32::consts::PI * (0.75 + 1.5 * t));
    let arc = |from: f32, to: f32, color: Color32| {
        let points = (0..=36)
            .map(|i| center + point(from + (to - from) * i as f32 / 36.) * 15.)
            .collect();
        painter.add(Shape::line(points, Stroke::new(2., color)));
    };
    arc(0., 1., p.edge);
    arc(0., current, p.accent);
    painter.circle_filled(center, 12., p.bg);
    painter.circle_stroke(
        center,
        12.,
        (
            1.,
            if response.hovered() || response.has_focus() {
                p.accent
            } else {
                p.edge
            },
        ),
    );
    painter.line_segment(
        [center + point(current) * 4., center + point(current) * 10.],
        (2., p.fg),
    );
    painter.text(
        center + vec2(24., -8.),
        Align2::LEFT_CENTER,
        param.name(),
        FontId::proportional(12.),
        p.muted,
    );
    painter.text(
        center + vec2(24., 8.),
        Align2::LEFT_CENTER,
        param.normalized_value_to_string(current, true),
        FontId::monospace(if param.value() == crate::pattern::NATURAL_TAIL {
            16.
        } else {
            11.
        }),
        p.fg,
    );
    response.on_hover_ui(|ui| {
        if param.name() == "Tail" {
            ui.label("Fade on stop or pattern change. Set ∞ for natural decay.");
        }
        ui.label(format!(
            "{} · Drag vertically · Shift for fine control · Double-click to reset",
            param.name()
        ));
    });
}

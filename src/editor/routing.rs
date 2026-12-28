use std::fmt::Write as _;

use egui::{Align, ComboBox, Label, Layout, RichText, ScrollArea, Ui, vec2};
use nice_plug::prelude::{IntParam, ParamSetter};

use super::{Palette, set};
use crate::pattern::{Routes, input_name};

pub(super) fn show(
    ui: &mut Ui,
    p: Palette,
    routes: &Routes,
    keys: &IntParam,
    setter: &ParamSetter<'_>,
    last: u32,
) {
    ui.spacing_mut().item_spacing.x = 32.;
    ui.columns(2, |columns| {
        let [notes, audio] = columns else { return };
        notes.spacing_mut().item_spacing.x = 8.;
        audio.spacing_mut().item_spacing.x = 8.;
        notes.strong("MIDI input");
        notes.add_space(6.);
        let current = keys.value();
        let mut target = current;
        ComboBox::from_id_salt("note-input")
            .width(notes.available_width())
            .truncate()
            .selected_text(target_name(routes, current))
            .show_ui(notes, |ui| {
                ui.spacing_mut().interact_size.y = 22.;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let orbits = routes
                    .keys
                    .iter()
                    .enumerate()
                    .filter_map(|(i, key)| key.is_some().then_some(i as i32));
                for value in [-1, -2].into_iter().chain(orbits) {
                    if ui
                        .selectable_value(&mut target, value, target_name(routes, value))
                        .clicked()
                    {
                        ui.close();
                    }
                }
            })
            .response
            .accessible_name("MIDI input")
            .on_hover_text("Auto picks the first pitched sound or the first playable sound.");
        if target != current {
            set(setter, keys, target);
        }
        notes.add_space(6.);
        if last == 0 {
            notes.weak("Note Input · All channels");
        } else {
            let key = (last & 127) as usize;
            let pitch = [
                "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
            ][key % 12];
            notes.weak(format!(
                "Last note   {pitch}{}  ({key})   ·   Ch {}",
                key as i32 / 12 - 1,
                last >> 8
            ));
        }
        notes.add_space(18.);
        notes.strong("MIDI output");
        notes.add_space(6.);
        ScrollArea::vertical()
            .id_salt("channels")
            .auto_shrink([false, false])
            .show(notes, |ui| {
                if routes.channels.iter().all(Option::is_none) {
                    ui.weak("Use .midi() to send a pattern");
                }
                for (i, channel) in routes.channels.iter().enumerate() {
                    if let Some(name) = channel {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Ch {:02}", i + 1))
                                    .monospace()
                                    .color(p.accent),
                            );
                            ui.add(Label::new(name).truncate());
                        });
                    }
                }
            });
        audio.strong("Stereo outputs");
        audio.add_space(6.);
        audio.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        ScrollArea::vertical()
            .id_salt("outputs")
            .auto_shrink([false, false])
            .show(audio, |ui| {
                output(ui, p, "Mix", "All orbits", 1);
                for (i, sound) in routes.orbits.iter().enumerate() {
                    if let Some(sound) = sound {
                        output(ui, p, &input_name(i as i32), sound, 3 + 2 * i);
                    }
                }
            });
    });
}

fn target_name(routes: &Routes, setting: i32) -> String {
    let mut name = input_name(setting);
    if let Some(orbit) = routes.input(setting) {
        if setting == -1 {
            let _ = write!(name, " · Orbit {orbit}");
        }
        if let Some(sound) = &routes.orbits[orbit] {
            let _ = write!(name, " · {sound}");
        }
    } else if setting >= 0 {
        name.push_str(" · Unavailable");
    }
    name
}

fn output(ui: &mut Ui, p: Palette, port: &str, sound: &str, left: usize) {
    ui.horizontal(|ui| {
        ui.allocate_ui(vec2(68., 24.), |ui| {
            ui.set_min_width(68.);
            ui.label(port);
        });
        ui.allocate_ui(vec2(ui.available_width() - 60., 24.), |ui| {
            ui.add(Label::new(RichText::new(sound).color(p.muted)).truncate());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let pair = format!("{left}/{}", left + 1);
            ui.label(RichText::new(pair).monospace().color(p.accent));
        });
    });
}

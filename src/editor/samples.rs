use std::{collections::HashSet, sync::atomic::Ordering};

use egui::{
    Align2, Button, FontId, Frame, Id, Label, Rect, RichText, ScrollArea, Shape, Stroke, TextEdit,
    Ui, pos2, vec2,
};
use rustel_engine::transpiler::{TidalExpr, TidalStmt, parse_tidal};

use super::{Language, Palette, code};
use crate::{
    TRACK_CHANNELS,
    catalog::{Bank, Section},
    input_name,
    pattern::{Monitor, Report},
};

pub(super) struct Browser {
    search: String,
    toggled: HashSet<Id>,
    expanded: Option<String>,
    levels: [f32; TRACK_CHANNELS],
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            search: String::new(),
            toggled: HashSet::new(),
            expanded: None,
            levels: [0.; TRACK_CHANNELS],
        }
    }
}

struct Row<'a> {
    name: &'a str,
    depth: usize,
    item: Item<'a>,
}

enum Item<'a> {
    Group {
        id: Id,
        open: bool,
        count: usize,
    },
    Input(usize),
    Sound {
        bank: &'a Bank,
        variant: Option<usize>,
        category: &'a str,
    },
}

impl<'a> Row<'a> {
    fn group(name: &'a str, depth: usize, id: Id, open: bool, count: usize) -> Self {
        Self {
            name,
            depth,
            item: Item::Group { id, open, count },
        }
    }

    fn insert(&self, source: &mut String, language: Language) {
        let expression = match self.item {
            Item::Input(i) => {
                let name = input_name(i);
                match language {
                    Language::Strudel => format!(r#"s("{name}")"#),
                    Language::Mondo => format!("s {name}"),
                    Language::Tidal => format!(r#"s "{name}""#),
                    Language::Mini => name,
                    Language::SuperCollider => return,
                }
            }
            Item::Sound { bank, variant, .. } => match language {
                Language::Mini => sound_name(bank, variant),
                Language::Mondo => {
                    let Ok(name) = serde_json::to_string(&bank.name) else {
                        return;
                    };
                    match variant {
                        Some(i) => format!("s {name}:{i}"),
                        None => format!("s {name}"),
                    }
                }
                Language::Strudel | Language::Tidal => {
                    let Ok(name) = serde_json::to_string(&sound_name(bank, variant)) else {
                        return;
                    };
                    if language == Language::Strudel {
                        format!("s({name})")
                    } else {
                        format!("s {name}")
                    }
                }
                Language::SuperCollider => return,
            },
            Item::Group { .. } => return,
        };
        append_lane(source, language, &expression);
    }
}

fn append_lane(source: &mut String, language: Language, expression: &str) {
    if language == Language::Mini && !source.trim().is_empty() {
        source.push(',');
    }
    if !source.is_empty() && !source.ends_with('\n') {
        source.push('\n');
    }
    match language {
        Language::Strudel => source.push_str("$: "),
        Language::Mondo => source.push_str("$ "),
        Language::Tidal => start_tidal_lane(source),
        Language::Mini => {}
        Language::SuperCollider => return,
    }
    source.push_str(expression);
}

fn pair_name(channel: usize) -> String {
    let first = channel / 2 * 2 + 1;
    format!("{first}/{}", first + 1)
}

fn insert_pair(source: &mut String, language: Language, channel: usize) {
    let first = channel / 2 * 2;
    let left = input_name(first);
    let right = input_name(first + 1);
    let expression = match language {
        Language::Strudel => format!(r#"stack(s("{left}").pan(0), s("{right}").pan(1))"#),
        Language::Mondo => format!("s {left} # pan 0 $ s {right} # pan 1"),
        Language::Tidal => format!(r#"stack [s "{left}" # pan 0, s "{right}" # pan 1]"#),
        Language::Mini | Language::SuperCollider => return,
    };
    append_lane(source, language, &expression);
}

fn start_tidal_lane(source: &mut String) {
    if let Ok(program) = parse_tidal(source)
        && let [TidalStmt::Expr(expr)] = program.stmts.as_slice()
    {
        let mut head = expr;
        while let TidalExpr::Apply(left, _) | TidalExpr::Infix { left, .. } = head {
            head = left;
        }
        if let TidalExpr::Var(name) = head
            && matches!(name.as_str(), "s" | "sound" | "n" | "note" | "stack")
        {
            source.insert_str(0, "d1 $ ");
        }
    }
    let lane = (1..=16)
        .map(|n| format!("d{n}"))
        .find(|name| !source.contains(name.as_str()))
        .unwrap_or_else(|| format!("p \"sample{}\"", source.lines().count() + 1));
    source.push_str(&lane);
    source.push_str(" $ ");
}

fn matches(text: &str, query: &str) -> bool {
    query.is_empty()
        || text
            .as_bytes()
            .windows(query.len())
            .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
}

impl Browser {
    fn rows<'a>(&self, sections: &'a [Section], detected: u64) -> Vec<Row<'a>> {
        let query = self.search.trim();
        let mut rows = Vec::new();
        let inputs = Id::unique("inputs");
        if detected != 0 {
            let open = !self.toggled.contains(&inputs);
            if query.is_empty() {
                rows.push(Row::group(
                    "Inputs",
                    0,
                    inputs,
                    open,
                    detected.count_ones() as usize,
                ));
            }
            if open || !query.is_empty() {
                let channel = query
                    .split_once(':')
                    .filter(|(kind, _)| kind.eq_ignore_ascii_case("in"))
                    .and_then(|(_, value)| value.parse::<usize>().ok());
                for i in 0..TRACK_CHANNELS {
                    if detected & (1 << i) != 0
                        && channel.map_or_else(
                            || {
                                matches("Inputs", query)
                                    || matches(&input_name(i), query)
                                    || matches(&pair_name(i), query)
                            },
                            |index| index == i,
                        )
                    {
                        rows.push(Row {
                            name: "",
                            depth: usize::from(query.is_empty()),
                            item: Item::Input(i),
                        });
                    }
                }
            }
        }
        for (index, section) in sections.iter().enumerate() {
            let mut depth = 0;
            if query.is_empty() && (sections.len() > 1 || detected != 0) {
                let id = Id::unique(("section", index, &section.name));
                let open = self.toggled.contains(&id);
                rows.push(Row::group(
                    &section.name,
                    depth,
                    id,
                    open,
                    section.banks.len(),
                ));
                if !open {
                    continue;
                }
                depth += 1;
            }
            for family in section.banks.chunk_by(|a, b| a.family() == b.family()) {
                let grouped = query.is_empty() && family.len() > 1;
                if grouped {
                    let name = family[0].family();
                    let id = Id::unique(("family", index, &section.name, name));
                    let open = self.toggled.contains(&id);
                    rows.push(Row::group(name, depth, id, open, family.len()));
                    if !open {
                        continue;
                    }
                }
                for bank in family {
                    if !matches(&bank.name, query)
                        && !matches(&section.name, query)
                        && !bank.files.iter().any(|file| matches(file, query))
                    {
                        continue;
                    }
                    let name = if grouped {
                        bank.name
                            .split_once('_')
                            .map_or(bank.name.as_str(), |(_, tail)| tail)
                    } else {
                        &bank.name
                    };
                    let depth = depth + usize::from(grouped);
                    let sound = |variant| Item::Sound {
                        bank,
                        variant,
                        category: &section.name,
                    };
                    rows.push(Row {
                        name,
                        depth,
                        item: sound(None),
                    });
                    if self.expanded.as_ref() == Some(&bank.name) {
                        for i in 0..bank.variants {
                            rows.push(Row {
                                name: bank.files.get(i).map_or("", String::as_str),
                                depth: depth + 1,
                                item: sound(Some(i)),
                            });
                        }
                    }
                }
            }
        }
        rows
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        report: &Report,
        monitor: &Monitor,
        language: Language,
        mut target: Option<(&mut String, usize)>,
    ) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0, p.panel);
        ui.painter()
            .vline(rect.left(), rect.y_range(), (1., p.edge));
        for (level, peak) in self.levels.iter_mut().zip(monitor.inputs.iter().flatten()) {
            let current = f32::from_bits(peak.swap(0, Ordering::Relaxed));
            *level = current.max(*level * 0.84);
        }
        Frame::NONE.inner_margin(10).show(ui, |ui| {
            let search = ui
                .add(
                    TextEdit::singleline(&mut self.search)
                        .align(Align2::LEFT_CENTER)
                        .hint_text("Search samples")
                        .desired_width(f32::INFINITY),
                )
                .accessible_name("Search samples");
            if let Some((id, error)) = &report.preview_error
                && monitor.preview.current(*id)
            {
                ui.add(Label::new(RichText::new(error).color(p.red)).truncate())
                    .on_hover_text(error);
            }
            ui.add_space(4.);
            let rows = self.rows(&report.sounds, monitor.detected.load(Ordering::Relaxed));
            if rows.is_empty() {
                ui.weak("No matches");
            }
            ui.spacing_mut().item_spacing.y = 1.;
            let mut scroll = ScrollArea::vertical().auto_shrink([false, false]);
            if search.changed() {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show_rows(ui, 26., rows.len(), |ui, range| {
                for row in &rows[range] {
                    self.draw(ui, p, row, monitor, language, &mut target);
                }
            });
        });
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        row: &Row<'_>,
        monitor: &Monitor,
        language: Language,
        target: &mut Option<(&mut String, usize)>,
    ) {
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 26.), egui::Sense::hover());
        let y = rect.center().y;
        let group = matches!(row.item, Item::Group { .. });
        let body = if group || target.is_none() {
            rect
        } else {
            rect.with_max_x(rect.right() - 28.)
        };
        let meter = pos2(body.right() - 72., y);
        let pair = Rect::from_center_size(meter - vec2(44., 0.), vec2(46., 24.));
        let label = match row.item {
            Item::Input(i) => input_name(i),
            Item::Sound {
                bank,
                variant: Some(i),
                ..
            } if row.name.is_empty() => format!("{}:{i}", bank.name),
            _ => row.name.to_owned(),
        };
        let hit = if matches!(row.item, Item::Input(_)) {
            body.with_max_x(pair.left() - 2.)
        } else {
            body
        };
        let response = ui
            .place(hit, Button::new("").frame(false).min_size(hit.size()))
            .accessible_name(&label);
        let hovered = response.hovered() || response.has_focus();
        let painter = ui.painter();
        if hovered {
            painter.rect_filled(hit, 3, p.edge);
        }
        let mut x = rect.left() + 10. + row.depth as f32 * 14.;
        let center = pos2(x, y);
        let mut end = hit.right() - 7.;
        let mut color = p.fg;
        let mut detail = String::new();
        let mut expand = None;
        let mut hint = None;
        match row.item {
            Item::Group { id, open, count } => {
                expand = Some(open);
                detail = count.to_string();
                if response.clicked() && !self.toggled.remove(&id) {
                    self.toggled.insert(id);
                }
            }
            Item::Input(i) => {
                color = p.accent;
                if hovered {
                    hint = Some(format!("DAW channel {} · Click to copy {label}", i + 1));
                }
                if response.clicked() || response.secondary_clicked() {
                    ui.ctx().copy_text(label.clone());
                }
                let pins = pair_name(i);
                let mut ink = p.muted;
                if let Some((source, slot)) = target
                    && !matches!(language, Language::Mini | Language::SuperCollider)
                {
                    let button = ui
                        .interact(
                            pair,
                            ui.scope_id().with(("input-pair", i)),
                            egui::Sense::click(),
                        )
                        .accessible_name(format!("Add DAW inputs {pins} as stereo"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Add both inputs as stereo. The + adds this channel only.");
                    if button.hovered() || button.has_focus() {
                        painter.rect_filled(pair, 3, p.edge);
                        ink = p.accent;
                    }
                    if button.clicked() {
                        code::checkpoint(ui, *slot, source);
                        insert_pair(source, language, i);
                    }
                }
                painter.text(
                    pair.center(),
                    Align2::CENTER_CENTER,
                    pins,
                    FontId::monospace(11.),
                    ink,
                );
                painter.text(
                    meter - vec2(13., 0.),
                    Align2::CENTER_CENTER,
                    if i.is_multiple_of(2) { "L" } else { "R" },
                    FontId::monospace(11.),
                    p.muted,
                );
                input_meter(ui, p, meter, self.levels[i]);
            }
            Item::Sound {
                bank,
                variant,
                category,
            } => {
                let index = variant.unwrap_or_default();
                let has_children =
                    variant.is_none() && (bank.variants > 1 || !bank.files.is_empty());
                if has_children {
                    detail = bank.variants.to_string();
                    expand = Some(self.expanded.as_ref() == Some(&bank.name));
                } else if !self.search.trim().is_empty() && variant.is_none() {
                    detail = category.into();
                }
                if response.clicked() {
                    monitor.preview.play(&bank.name, index);
                    if has_children {
                        self.expanded = (expand == Some(false)).then(|| bank.name.clone());
                    }
                }
                if response.secondary_clicked() {
                    ui.ctx().copy_text(sound_name(bank, variant));
                }
                if hovered {
                    hint = Some(format!(
                        "{} · Click to preview · Right-click to copy",
                        sound_name(bank, variant)
                    ));
                }
                if !has_children {
                    painter.add(Shape::convex_polygon(
                        vec![
                            center + vec2(-2.5, -4.),
                            center + vec2(4., 0.),
                            center + vec2(-2.5, 4.),
                        ],
                        if hovered { p.accent } else { p.muted },
                        Stroke::NONE,
                    ));
                }
            }
        }
        if let Some(open) = expand {
            let dir = if open { vec2(0., 1.) } else { vec2(1., 0.) };
            let side = vec2(dir.y, -dir.x);
            for sign in [-1., 1.] {
                painter.line_segment(
                    [center - dir * 2. + side * sign * 3.5, center + dir * 1.5],
                    (1.35, p.muted),
                );
            }
        }
        if !detail.is_empty() {
            end = painter
                .text(
                    pos2(end, y),
                    Align2::RIGHT_CENTER,
                    detail,
                    FontId::monospace(11.),
                    p.muted,
                )
                .left()
                - 10.;
        }
        x += 14.;
        let font = if group {
            FontId::proportional(13.)
        } else {
            FontId::monospace(13.)
        };
        painter.with_clip_rect(body.with_max_x(end)).text(
            pos2(x, y),
            Align2::LEFT_CENTER,
            &label,
            font,
            color,
        );
        if let Some(hint) = hint {
            response.on_hover_text(hint);
        }
        if !group && let Some((source, slot)) = target {
            let plus = Rect::from_center_size(pos2(rect.right() - 13., y), vec2(26., 26.));
            let add = ui
                .place(plus, Button::new("+").frame(false).min_size(plus.size()))
                .accessible_name(format!("Add {label} to pattern"))
                .on_hover_text("Add a lane");
            if add.clicked() {
                code::checkpoint(ui, *slot, source);
                row.insert(source, language);
            }
        }
    }
}

fn sound_name(bank: &Bank, variant: Option<usize>) -> String {
    variant.map_or_else(|| bank.name.clone(), |i| format!("{}:{i}", bank.name))
}

fn input_meter(ui: &Ui, p: Palette, left: egui::Pos2, level: f32) {
    let db = 20. * level.log10();
    for i in 0..16 {
        let threshold = -48. + i as f32 * 3.;
        let color = if db < threshold {
            p.edge
        } else if i == 15 {
            p.red
        } else if i >= 13 {
            p.yellow
        } else {
            p.green
        };
        let cell = Rect::from_center_size(left + vec2(4. * i as f32, 0.), vec2(3., 8.));
        ui.painter().rect_filled(cell, 1, color);
    }
}

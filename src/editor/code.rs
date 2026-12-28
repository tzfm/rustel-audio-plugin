use std::ops::Range;

use egui::{
    Align2, Color32, Event, EventFilter, FontId, Frame, Key, Margin, Modifiers, ScrollArea, Shape,
    Stroke, TextBuffer, TextEdit, Ui, pos2,
    text::{CharIndex, LayoutJob, TextFormat},
    vec2,
};

use super::{Language, Palette};
use crate::pattern::Highlight;
use crate::settings::{Events, Settings};

pub(super) struct Decor<'a> {
    pub language: Language,
    pub events: &'a [Highlight],
    pub cycle: f64,
    pub cps: f64,
    pub error: Option<&'a Range<usize>>,
    pub settings: &'a Settings,
}

struct Mark {
    bytes: Range<usize>,
    columns: Range<usize>,
    strength: f32,
}

impl Decor<'_> {
    fn marks(&self, source: &str) -> Vec<Mark> {
        let mut marks = Vec::new();
        if self.settings.events == Events::Off {
            return marks;
        }
        for event in self.events {
            let age = (self.cycle - event.time.start) / self.cps;
            let tail = (self.cycle - event.time.end) / self.cps;
            if age < 0. || tail >= 0.1 {
                continue;
            }
            let strength = match self.settings.events {
                Events::Fade => (age / 0.04).min(1.).min(1. - tail / 0.1) as f32,
                Events::Solid if tail < 0. => 1.,
                _ => continue,
            };
            for bytes in &event.ranges {
                let Some(text) = source.get(bytes.clone()) else {
                    continue;
                };
                let start = source[..bytes.start].chars().count();
                marks.push(Mark {
                    bytes: bytes.clone(),
                    columns: start..start + text.chars().count(),
                    strength,
                });
            }
        }
        marks.sort_unstable_by_key(|m| (m.bytes.start, m.bytes.end));
        marks.dedup_by(|a, b| {
            if a.bytes != b.bytes {
                return false;
            }
            b.strength = b.strength.max(a.strength);
            true
        });
        marks
    }
}

#[derive(Default, PartialEq)]
enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
}

#[derive(Default)]
pub(super) struct Code {
    mode: Mode,
    focus_requested: bool,
}

impl Code {
    pub(super) fn request_focus(&mut self) {
        self.focus_requested = true;
    }

    pub(super) fn mode(&self) -> &'static str {
        match self.mode {
            Mode::Normal => "VIM NORMAL",
            Mode::Insert => "VIM INSERT",
            Mode::Visual => "VIM VISUAL",
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        source: &mut dyn TextBuffer,
        slot: usize,
        palette: Palette,
        decor: &Decor<'_>,
    ) -> bool {
        let active = decor.marks(source.as_str());
        let vim = decor.settings.vim;
        let size = egui::TextStyle::Body.resolve(ui.style()).size + 2.;
        let id = ui.make_persistent_id(("source", slot));
        if vim && ui.memory(|m| m.has_focus(id)) {
            ui.input_mut(|input| {
                let mut paste = false;
                input
                    .events
                    .retain_mut(|event| self.vim_key(event, &mut paste));
            });
        } else {
            self.mode = Mode::Normal;
        }

        let bounds = ui.available_rect_before_wrap();
        ui.painter().rect_filled(bounds, 0, palette.bg);
        ui.painter()
            .vline(bounds.left() + 38.0, bounds.y_range(), (1.0, palette.edge));
        let painter = ui.painter_at(bounds);
        let background = painter.add(Shape::Noop);
        let mut layout = |ui: &Ui, buf: &dyn TextBuffer, width: f32| {
            let job = highlight(buf.as_str(), width, palette, &active, decor, size);
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let output = ScrollArea::vertical()
            .id_salt(("scroll", slot))
            .auto_shrink(false)
            .show(ui, |ui| {
                TextEdit::multiline(source)
                    .id(id)
                    .font(FontId::monospace(size))
                    .frame(Frame::NONE.inner_margin(Margin {
                        left: 52,
                        ..Margin::same(12)
                    }))
                    .align(Align2::LEFT_TOP)
                    .desired_width(f32::INFINITY)
                    .min_size(vec2(0.0, bounds.height()))
                    .cursor_at_end(false)
                    .event_filter(EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        tab: !vim || self.mode == Mode::Insert,
                        escape: self.mode != Mode::Normal,
                    })
                    .layouter(&mut layout)
                    .show(ui)
            })
            .inner;
        if std::mem::take(&mut self.focus_requested) {
            output.response.request_focus();
        }
        let cursor = output
            .cursor_range
            .map(|c| output.galley.layout_from_cursor(c.primary).row);
        let mut shapes = Vec::new();
        let mut column = 0;
        let mut number = 1;
        let mut start = true;
        for (index, row) in output.galley.rows.iter().enumerate() {
            let y = output.galley_pos.y + row.rect().center().y;
            if y > bounds.bottom() + size {
                break;
            }
            if start && y >= bounds.top() - size {
                let color = if cursor == Some(index) {
                    palette.accent
                } else {
                    palette.muted
                };
                painter.text(
                    pos2(bounds.left() + 28.0, y),
                    Align2::RIGHT_CENTER,
                    number,
                    FontId::monospace(12.0),
                    color,
                );
            }
            if !output.response.changed() && y >= bounds.top() - size {
                let rect = row
                    .rect()
                    .translate(output.galley_pos.to_vec2())
                    .shrink2(vec2(0., 2.));
                for mark in &active {
                    let left = mark.columns.start.saturating_sub(column);
                    let right = mark
                        .columns
                        .end
                        .saturating_sub(column)
                        .min(row.glyphs.len());
                    if left >= right {
                        continue;
                    }
                    let span = rect
                        .with_min_x(rect.left() + row.x_offset(CharIndex(left)))
                        .with_max_x(rect.left() + row.x_offset(CharIndex(right)))
                        .expand2(vec2(0.75, 0.));
                    let fill = palette.bg.lerp_to_gamma(palette.yellow, mark.strength);
                    shapes.push(Shape::rect_filled(span, 2, fill));
                }
            }
            column += row.char_count_including_newline().0;
            start = row.ends_with_newline;
            number += usize::from(start);
        }
        painter.set(background, Shape::Vec(shapes));
        output.response.changed()
    }

    fn vim_key(&mut self, event: &mut Event, paste: &mut bool) -> bool {
        if let Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = event
        {
            // The adapter sends a paste shortcut followed by a Text event.
            *paste =
                (*key == Key::V && modifiers.command) || (*key == Key::Insert && modifiers.shift);
            if *key == Key::Escape {
                let visual = self.mode == Mode::Visual;
                self.mode = Mode::Normal;
                *key = Key::ArrowLeft;
                return visual;
            }
            return self.mode == Mode::Insert
                || !matches!(key, Key::Enter | Key::Backspace | Key::Tab);
        }
        let Event::Text(text) = event else {
            return true;
        };
        if self.mode == Mode::Insert {
            return true;
        }
        if std::mem::take(paste) || text.chars().nth(1).is_some() {
            self.mode = Mode::Normal;
            return true;
        }
        let mut modifiers = Modifiers::NONE;
        let key = match text.as_str() {
            "i" | "a" | "I" | "A" => {
                self.mode = Mode::Insert;
                match text.as_str() {
                    "a" => Key::ArrowRight,
                    "I" => Key::Home,
                    "A" => Key::End,
                    _ => return false,
                }
            }
            "v" if self.mode == Mode::Visual => {
                self.mode = Mode::Normal;
                Key::ArrowLeft
            }
            "v" => {
                self.mode = Mode::Visual;
                Key::ArrowRight
            }
            "d" if self.mode == Mode::Visual => {
                self.mode = Mode::Normal;
                Key::Delete
            }
            "y" if self.mode == Mode::Visual => {
                *event = Event::Copy;
                return true;
            }
            "h" => Key::ArrowLeft,
            "j" => Key::ArrowDown,
            "k" => Key::ArrowUp,
            "l" => Key::ArrowRight,
            "0" => Key::Home,
            "$" => Key::End,
            "w" | "b" => {
                modifiers.ctrl = true;
                if text == "w" {
                    Key::ArrowRight
                } else {
                    Key::ArrowLeft
                }
            }
            "x" => {
                self.mode = Mode::Normal;
                Key::Delete
            }
            "u" => {
                self.mode = Mode::Normal;
                modifiers.command = true;
                Key::Z
            }
            _ => return false,
        };
        modifiers.shift = self.mode == Mode::Visual;
        *event = Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        true
    }
}

fn highlight(
    text: &str,
    width: f32,
    p: Palette,
    active: &[Mark],
    decor: &Decor<'_>,
    size: f32,
) -> LayoutJob {
    let mut job = LayoutJob {
        text: String::with_capacity(text.len()),
        keep_trailing_whitespace: true,
        ..Default::default()
    };
    job.wrap.max_width = width;
    let mut active = active
        .iter()
        .filter(|mark| text.get(mark.bytes.clone()).is_some())
        .peekable();
    let error = decor.error.map(|span| {
        let from = text.floor_char_boundary(span.start.min(text.len().saturating_sub(1)));
        from..text.ceil_char_boundary(span.end.max(from + 1).min(text.len()))
    });
    let mut from = 0;
    loop {
        let (length, color) = token(&text[from..], p, decor.language);
        let end = from + length;
        loop {
            while active.next_if(|mark| mark.bytes.end <= from).is_some() {}
            let mut to = end;
            let mut format = TextFormat {
                font_id: FontId::monospace(size),
                line_height: Some(size + 8.),
                color,
                ..Default::default()
            };
            if let Some(mark) = active.peek()
                && split_at_mark(Some(&mark.bytes), from, &mut to)
            {
                format.color = if mark.strength >= 0.5 { p.bg } else { p.fg };
            }
            if split_at_mark(error.as_ref(), from, &mut to) {
                format.underline = Stroke::new(1.5, p.red);
            }
            job.append(&text[from..to], 0.0, format);
            from = to;
            if from == end {
                break;
            }
        }
        if from == text.len() {
            return job;
        }
    }
}

fn split_at_mark(span: Option<&Range<usize>>, from: usize, to: &mut usize) -> bool {
    let Some(span) = span else { return false };
    if from < span.start {
        *to = (*to).min(span.start);
    } else if from < span.end {
        *to = (*to).min(span.end);
        return true;
    }
    false
}

fn token(text: &str, p: Palette, language: Language) -> (usize, Color32) {
    let mut chars = text.char_indices();
    let Some((_, first)) = chars.next() else {
        return (0, p.fg);
    };
    let tidal = language == Language::Tidal;
    let sc = language == Language::SuperCollider;
    match first {
        '-' if tidal && text.starts_with("--") => (text.find('\n').unwrap_or(text.len()), p.muted),
        '{' if tidal && text.starts_with("{-") => {
            (text[2..].find("-}").map_or(text.len(), |i| i + 4), p.muted)
        }
        '/' if !tidal && text.starts_with("//") => (text.find('\n').unwrap_or(text.len()), p.muted),
        '/' if !tidal && text.starts_with("/*") => {
            (text[2..].find("*/").map_or(text.len(), |i| i + 4), p.muted)
        }
        '\\' | '~' if sc => {
            let end = chars
                .find(|&(_, c)| !c.is_alphanumeric() && c != '_')
                .map_or(text.len(), |(i, _)| i);
            (end, if first == '\\' { p.green } else { p.accent })
        }
        '"' | '\'' | '`' => {
            while let Some((i, ch)) = chars.next() {
                if ch == first {
                    return (i + 1, p.green);
                }
                if ch == '\\' {
                    chars.next();
                }
            }
            (text.len(), p.green)
        }
        '0'..='9' => (
            text.find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(text.len()),
            p.yellow,
        ),
        c if c.is_alphabetic() || c == '_' || c == '$' && language == Language::Strudel => {
            let end = text
                .find(|c: char| {
                    !(c.is_alphanumeric()
                        || c == '_'
                        || c == '$' && language == Language::Strudel
                        || tidal && c == '\'')
                })
                .unwrap_or(text.len());
            let color = match &text[..end] {
                _ if language == Language::Mini => p.green,
                "where" | "in" | "do" | "then" if tidal => p.purple,
                "arg" | "this" | "nil" | "true" | "false" if sc => p.purple,
                _ if sc && first.is_uppercase() => p.blue,
                "s" | "note" | "sound" | "stack"
                    if matches!(language, Language::Mondo | Language::Tidal) =>
                {
                    p.blue
                }
                "const" | "let" | "var" | "return" | "function" | "async" | "await" | "if"
                | "else" => p.purple,
                _ if text[end..].starts_with(':') => p.accent,
                _ if text[end..].trim_start().starts_with('(') => p.blue,
                _ => p.fg,
            };
            (end, color)
        }
        c if c.is_whitespace() => (
            text.find(|c: char| !c.is_whitespace())
                .unwrap_or(text.len()),
            p.fg,
        ),
        _ => (first.len_utf8(), p.purple),
    }
}

use egui::{Button, Color32, Painter, Pos2, Rect, Shape, Ui, vec2};

use super::{Language, Palette, Pattern, Settings, child};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Undo,
    Redo,
    Format,
    Wrap,
}

pub(super) fn show(
    ui: &mut Ui,
    rect: Rect,
    p: Palette,
    pattern: &Pattern,
    locked: bool,
    settings: &Settings,
) -> Option<Tool> {
    let mut clicked = None;
    let center = rect.center();
    ui.painter()
        .vline(center.x, center.y - 8.0..=center.y + 8., (1., p.edge));
    let strudel = pattern.language == Language::Strudel;
    for (tool, offset, name) in [
        (Tool::Undo, -1.5, "Undo"),
        (Tool::Redo, -0.5, "Redo"),
        (Tool::Format, 0.5, "Format code"),
        (Tool::Wrap, 1.5, "Word wrap"),
    ] {
        let x = offset * 30. + if offset < 0. { -4. } else { 4. };
        let area = Rect::from_center_size(center + vec2(x, 0.), vec2(30., 30.));
        let mut part = child(ui, area);
        part.spacing_mut().interact_size.y = area.height();
        if tool != Tool::Wrap
            && (locked || tool == Tool::Format && (!strudel || pattern.source.is_empty()))
        {
            part.disable();
        }
        let hint = match tool {
            Tool::Undo if cfg!(target_os = "macos") => "Undo (⌘Z)",
            Tool::Undo => "Undo (Ctrl+Z)",
            Tool::Redo if cfg!(target_os = "macos") => "Redo (⇧⌘Z)",
            Tool::Redo => "Redo (Ctrl+Y)",
            Tool::Format if !strudel => "Formatting is available for Strudel",
            Tool::Format => "Format selection or pattern",
            Tool::Wrap => name,
        };
        let selected = tool == Tool::Wrap && !settings.no_wrap;
        let button = Button::new("")
            .frame(false)
            .min_size(area.size())
            .selected(selected);
        let response = part
            .place(area, button)
            .accessible_name(name)
            .on_hover_text(hint)
            .on_disabled_hover_text(hint);
        let ink = if !response.enabled() {
            p.muted.lerp_to_gamma(p.bg, 0.55)
        } else if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(area.shrink(1.), 3, p.edge);
            p.fg
        } else if selected {
            p.accent
        } else {
            p.muted
        };
        tool.paint(ui.painter(), area.center(), ink);
        if response.clicked() {
            clicked = Some(tool);
        }
    }
    clicked
}

impl Tool {
    fn paint(self, painter: &Painter, center: Pos2, ink: Color32) {
        let stroke = (1.5, ink);
        let point = |x, y| center + vec2(x, y);
        let line = |x, y, end| painter.line_segment([point(x, y), point(end, y)], stroke);
        match self {
            Self::Undo | Self::Redo => {
                let dir = if self == Self::Undo { 1. } else { -1. };
                let path = [(-2., -6.), (-6., -2.), (-2., 2.)];
                painter.add(Shape::line(
                    path.map(|(x, y)| point(x * dir, y)).to_vec(),
                    stroke,
                ));
                let path = [
                    (-6., -2.),
                    (1., -2.),
                    (3.5, -1.5),
                    (5., 0.),
                    (6., 2.),
                    (6., 5.),
                ];
                painter.add(Shape::line(
                    path.map(|(x, y)| point(x * dir, y)).to_vec(),
                    stroke,
                ));
            }
            Self::Format => {
                line(-6., -6., 6.);
                line(-2., -2., 6.);
                line(-2., 2., 3.);
                line(-6., 6., 6.);
            }
            Self::Wrap => {
                line(-6., -5., 6.);
                line(-6., 5., -2.);
                painter.add(Shape::line(
                    vec![
                        point(-6., -1.),
                        point(4., -1.),
                        point(6., 0.),
                        point(6.5, 2.),
                        point(6., 4.),
                        point(4., 5.),
                        point(1., 5.),
                    ],
                    stroke,
                ));
                painter.add(Shape::line(
                    vec![point(3.5, 2.5), point(1., 5.), point(3.5, 7.5)],
                    stroke,
                ));
            }
        }
    }
}

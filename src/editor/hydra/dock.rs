use std::f32::consts::TAU;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui::{Button, Rect, Shape, Ui, vec2};

use super::{Controls, Display, Hydra, Monitor};
use crate::editor::{Palette, child};

const TAB_WIDTH: f32 = 34.;
pub(in crate::editor) const MIN_WIDTH: f32 = 736. + TAB_WIDTH + 1.;

#[derive(Default)]
pub(super) enum Rack {
    #[default]
    Closed,
    Resizing {
        from: f32,
        opening: bool,
        at: Instant,
    },
    Open(f32),
}

impl Rack {
    pub(super) fn is_open(&self) -> bool {
        matches!(self, Self::Open(_))
    }

    fn width(&mut self, ui: &Ui, controls: &Controls) -> f32 {
        let bounds = ui.max_rect();
        let width = bounds.width();
        let opening = controls.hydra() == Hydra::Docked;
        if let Self::Resizing {
            from,
            opening: growing,
            at,
        } = *self
        {
            if growing && width >= from + 200. {
                *self = Self::Open(width - from);
            } else if (!growing && width < from) || at.elapsed() > Duration::from_millis(600) {
                *self = Self::Closed;
                if growing && opening {
                    controls.set_hydra(Hydra::Collapsed);
                    return 0.;
                }
            } else {
                ui.ctx().request_repaint();
                return 0.;
            }
        }
        let target = match *self {
            Self::Closed if opening => {
                width + (bounds.height() * 416. / 464.).round().clamp(320., 640.)
            }
            Self::Open(extra) => {
                let room = (width - MIN_WIDTH).max(0.);
                if room < 200. {
                    controls.set_hydra(Hydra::Collapsed);
                    *self = Self::Closed;
                    return 0.;
                }
                if opening {
                    return extra.min(room);
                }
                width - extra.min(room)
            }
            _ => return 0.,
        };
        *self = Self::Resizing {
            from: width,
            opening,
            at: Instant::now(),
        };
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(
                target,
                bounds.height(),
            )));
        0.
    }
}

impl Display {
    pub(in crate::editor) fn panel(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        controls: &Controls,
        monitor: &Monitor,
    ) -> (Rect, Rect) {
        let bounds = ui.max_rect();
        let width = self.rack.width(ui, controls);
        let right = bounds.right() - width;
        let header = bounds
            .with_max_x(right - TAB_WIDTH - 1.)
            .with_max_y(bounds.top() + 54.);
        let center = egui::pos2(right - TAB_WIDTH * 0.5, header.center().y);
        let divider = if width > 0. {
            let panel = bounds.with_min_x(right - TAB_WIDTH);
            self.picture(ui, panel, p, controls, monitor);
            panel.left()
        } else {
            right
        };
        ui.painter()
            .vline(divider - 0.5, bounds.y_range(), (1., p.edge));
        self.tab(ui, p, controls, monitor, center);
        (bounds.with_max_x(divider - 1.), header)
    }

    fn tab(
        &self,
        ui: &mut Ui,
        p: Palette,
        controls: &Controls,
        monitor: &Monitor,
        center: egui::Pos2,
    ) {
        let expanded = self.rack.is_open();
        let tab = Rect::from_center_size(center, vec2(TAB_WIDTH, 30.));
        let mode = controls.hydra();
        let action = match mode {
            Hydra::Floating => "Dock Hydra",
            _ if expanded => "Collapse Hydra",
            _ => "Show Hydra",
        };
        let toggle = child(ui, tab)
            .place(tab, Button::new("").frame(false).min_size(tab.size()))
            .accessible_name(action)
            .on_hover_text(action);
        let hover = toggle.hovered() || toggle.has_focus();
        if toggle.clicked() {
            controls.set_hydra(if expanded {
                Hydra::Collapsed
            } else {
                Hydra::Docked
            });
        }
        let live = monitor.running.load(Ordering::Relaxed)
            && (mode != Hydra::Collapsed || monitor.visuals.has_scene.load(Ordering::Relaxed));
        let radius = if expanded {
            egui::CornerRadius {
                nw: 0,
                sw: 0,
                ne: 4,
                se: 4,
            }
        } else {
            egui::CornerRadius {
                nw: 4,
                sw: 4,
                ne: 0,
                se: 0,
            }
        };
        let fill = if hover { p.edge } else { p.bg };
        ui.painter()
            .rect(tab, radius, fill, (1., p.edge), egui::StrokeKind::Inside);
        let sign = if expanded { -1. } else { 1. };
        let phase = if live {
            ui.input(|i| (i.time % 6.) as f32) * TAU / 6.
        } else {
            0.
        };
        let mark = center - vec2(5. * sign, 0.);
        let ink = if live || hover || mode != Hydra::Collapsed {
            p.accent
        } else {
            p.muted
        };
        let breath = (phase * 2.).sin();
        let stretch = (phase * 3.).sin();
        let flex = phase.sin();
        let points = (0_u16..48)
            .map(|i| {
                let a = f32::from(i) * TAU / 48.;
                let (y, x) = a.sin_cos();
                let lobe = (3. * a).cos();
                let radius = 5.42
                    + 0.42 * breath
                    + (1.24 + 0.78 * stretch) * lobe
                    + 0.65 * flex * (x * x - y * y);
                mark + vec2(x, y) * radius
            })
            .collect();
        ui.painter().add(Shape::closed_line(points, (1.36, ink)));
        ui.painter().circle_filled(mark, 1.05 + 0.28 * breath, ink);
        let arrow = center + vec2(9. * sign, 0.);
        ui.painter().add(Shape::line(
            vec![
                arrow + vec2(-1.75 * sign, -3.5),
                arrow + vec2(1.75 * sign, 0.),
                arrow + vec2(-1.75 * sign, 3.5),
            ],
            (1.35, if hover { p.fg } else { p.muted }),
        ));
    }

    fn picture(
        &mut self,
        ui: &mut Ui,
        panel: Rect,
        p: Palette,
        controls: &Controls,
        monitor: &Monitor,
    ) {
        let scale = (640. / panel.width().max(panel.height())).min(1.);
        monitor.visuals.show(
            (panel.width() * scale).round() as u16,
            (panel.height() * scale).round() as u16,
        );
        self.dock.draw(&child(ui, panel), panel, &monitor.visuals);
        let c = panel.right_top() + vec2(-20., 20.);
        let area = Rect::from_center_size(c, vec2(26., 26.));
        let pop = child(ui, area)
            .place(area, Button::new("").frame(false).min_size(area.size()))
            .accessible_name("Pop out Hydra")
            .on_hover_text("Pop out Hydra");
        if pop.clicked() {
            controls.set_hydra(Hydra::Floating);
        }
        if ui.rect_contains_pointer(panel) || pop.has_focus() {
            ui.painter().rect_filled(area, 4, p.bg);
            let stroke = (1.4, if pop.hovered() { p.accent } else { p.fg });
            let poly = |coords: &[(f32, f32)]| {
                ui.painter().line(
                    coords.iter().map(|&(x, y)| c + vec2(x, y)).collect(),
                    stroke,
                );
            };
            poly(&[(-1., -5.), (-6., -5.), (-6., 6.), (5., 6.), (5., 1.)]);
            poly(&[(1., -6.), (6., -6.), (6., -1.)]);
            poly(&[(-1., 1.), (6., -6.)]);
        }
    }
}

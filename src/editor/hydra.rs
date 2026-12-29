mod dock;
pub(super) use dock::MIN_WIDTH;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::sync::{Arc, atomic::Ordering};
use std::time::Duration;

use egui::{
    Align2, Button, Color32, ColorImage, CursorIcon, FontId, Rect, Sense, Stroke, TextureHandle,
    TextureOptions, Ui, ViewportCommand, pos2, vec2,
};
use nice_plug::editor::dpi::LogicalSize;
use nice_plug_egui::{self as gui, baseview::Window};

use crate::pattern::{Controls, Hydra, Monitor};
use crate::visuals::Visuals;

#[cfg(not(target_os = "linux"))]
type Handle = fragile::Sticky<Window>;

#[derive(Default)]
pub(super) struct Display {
    rack: dock::Rack,
    dock: Canvas,
    handle: Option<Handle>,
    pub error: Option<String>,
}

impl Display {
    pub fn clear_texture(&mut self) {
        self.dock.texture = None;
    }

    pub fn sync(&mut self, track: &str, controls: &Arc<Controls>, monitor: &Arc<Monitor>) {
        let mode = controls.hydra();
        let floating = mode == Hydra::Floating;
        let closed = matches!(self.rack, dock::Rack::Closed);
        if floating {
            monitor.visuals.show(640, 360);
        } else if closed {
            monitor.visuals.hide();
        }
        if floating || closed {
            self.clear_texture();
        }
        if !floating {
            self.handle = None;
            return;
        }
        if self.handle.is_none() {
            let view = View {
                controls: Arc::clone(controls),
                monitor: Arc::clone(monitor),
                canvas: Canvas::default(),
                pinned: None,
                resize_width: None,
            };
            match launch(title(track.trim(), controls), view) {
                Ok(handle) => {
                    self.error = None;
                    self.handle = Some(handle);
                }
                Err(message) => {
                    self.error = Some(message);
                    controls.set_hydra(Hydra::Docked);
                }
            }
        }
    }
}

fn title(track: &str, controls: &Controls) -> String {
    if !track.is_empty() {
        return format!("{track} · Hydra");
    }
    let slots = controls.bank.slots();
    let name = slots[controls.slot()].name.trim();
    if name.is_empty() {
        "rustel · Hydra".to_owned()
    } else {
        format!("{name} · Hydra")
    }
}

#[cfg(not(target_os = "linux"))]
fn launch(title: String, view: View) -> Result<Handle, String> {
    create(title, view).map(Handle::new)
}

// Each X11 editor runs on a temporary thread. Keep the popup on its own thread across detach.
#[cfg(target_os = "linux")]
struct Handle {
    stop: std::sync::mpsc::SyncSender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "linux")]
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(target_os = "linux")]
fn launch(title: String, view: View) -> Result<Handle, String> {
    use std::sync::mpsc::sync_channel;
    let (ready, result) = sync_channel(1);
    let (stop, wait) = sync_channel(1);
    let thread = std::thread::Builder::new()
        .spawn(move || match create(title, view) {
            Ok(_window) => {
                if ready.send(Ok(())).is_ok() {
                    let _ = wait.recv();
                }
            }
            Err(message) => {
                let _ = ready.send(Err(message));
            }
        })
        .map_err(|e| e.to_string())?;
    let handle = Handle {
        stop,
        thread: Some(thread),
    };
    result.recv().map_err(|e| e.to_string())??;
    Ok(handle)
}

fn create(title: String, view: View) -> Result<Window, String> {
    let size = view.controls.hydra_size.load(Ordering::Relaxed);
    let width = ((size >> 32) as u32).clamp(224, 3840);
    let height = (size as u32).clamp(126, 2160);
    let settings = gui::EguiWindowSettings::new()
        .with_title(title)
        .with_size(LogicalSize::new(f64::from(width), f64::from(height)))
        .with_min_size(Some(LogicalSize::new(224., 126.)))
        .with_resizable(true);
    let window = gui::EguiWindow::create(settings, view).map_err(|e| e.to_string())?;
    window.show().map_err(|e| e.to_string())?;
    Ok(window)
}

struct View {
    controls: Arc<Controls>,
    monitor: Arc<Monitor>,
    canvas: Canvas,
    pinned: Option<bool>,
    resize_width: Option<f32>,
}

impl gui::App for View {
    #[cfg(not(target_os = "linux"))]
    fn build(
        &mut self,
        _: egui::Context,
        frame: &mut gui::Frame,
    ) -> Result<(), gui::baseview::HandlerError> {
        self.configure(frame);
        Ok(())
    }

    fn resized(&mut self, size: gui::baseview::WindowSize) {
        let logical = size.logical;
        if logical.width > 0. && logical.height > 0. {
            self.controls.hydra_size.store(
                ((logical.width.round() as u64) << 32) | logical.height.round() as u64,
                Ordering::Relaxed,
            );
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut gui::Frame) {
        if self.controls.hydra() != Hydra::Floating {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let pinned = self.configure(frame);
        self.canvas.draw(ui, ui.max_rect(), &self.monitor.visuals);
        self.overlay(ui, frame, pinned);
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

#[derive(Default)]
struct Canvas {
    texture: Option<TextureHandle>,
}

impl Canvas {
    fn draw(&mut self, ui: &Ui, bounds: Rect, visuals: &Visuals) {
        ui.painter().rect_filled(bounds, 0, Color32::BLACK);
        if let Some((w, h, rgba)) = visuals.take_frame() {
            let image = ColorImage::from_rgba_unmultiplied([usize::from(w), usize::from(h)], &rgba);
            if let Some(texture) = &mut self.texture {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.texture = Some(
                    ui.ctx()
                        .load_texture("hydra", image, TextureOptions::LINEAR),
                );
            }
        }
        if let Some(message) = visuals.status() {
            ui.painter().text(
                bounds.center(),
                Align2::CENTER_CENTER,
                message,
                FontId::proportional(14.),
                Color32::LIGHT_GRAY,
            );
        } else if let Some(texture) = &self.texture {
            let size = texture.size_vec2();
            let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
            ui.painter().image(
                texture.id(),
                Rect::from_center_size(bounds.center(), size * scale),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}

impl View {
    fn configure(&mut self, frame: &gui::Frame) -> bool {
        let pinned = self.controls.hydra_pinned.load(Ordering::Relaxed);
        if self.pinned != Some(pinned) {
            let window = frame.baseview_window();
            #[cfg(windows)]
            {
                let actual = windows::configure(window, pinned);
                if actual != pinned {
                    self.controls.hydra_pinned.store(actual, Ordering::Relaxed);
                    self.pinned = Some(actual);
                    return actual;
                }
            }
            #[cfg(target_os = "macos")]
            macos::configure(window, pinned);
            #[cfg(target_os = "linux")]
            linux::configure(window, pinned);
            self.pinned = Some(pinned);
        }
        pinned
    }

    fn overlay(&mut self, ui: &mut Ui, frame: &gui::Frame, pinned: bool) {
        let bounds = ui.max_rect();
        let tools = Rect::from_min_size(bounds.right_top() + vec2(-68., 8.), vec2(60., 30.));
        let grip = Rect::from_min_size(bounds.right_bottom() - vec2(24., 24.), vec2(24., 24.));
        let surface = ui.interact(bounds, ui.scope_id().with("video"), Sense::drag());
        if ui.rect_contains_pointer(grip) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
        }
        let origin = ui.input(|i| i.pointer.press_origin());
        if surface.drag_started() {
            self.resize_width = origin.filter(|p| grip.contains(*p)).map(|_| bounds.width());
        }
        if let Some(width) = self.resize_width
            && let Some(delta) = surface.total_drag_delta()
        {
            let change = if delta.x.abs() >= delta.y.abs() {
                delta.x
            } else {
                delta.y * 16. / 9.
            };
            let width = (width + change).clamp(224., 3840.);
            ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::InnerSize(vec2(width, width * 9. / 16.)));
        } else if surface.dragged_by(egui::PointerButton::Primary)
            && let Some(origin) = origin
            && !tools.contains(origin)
        {
            let window = frame.baseview_window();
            #[cfg(windows)]
            windows::drag(window, (origin - bounds.min) * ui.ctx().pixels_per_point());
            #[cfg(target_os = "macos")]
            if surface.drag_started() {
                macos::drag(window);
            }
            #[cfg(target_os = "linux")]
            if surface.drag_started() {
                linux::drag(window);
            }
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        let active = ui.input(|i| {
            let pointer = &i.pointer;
            let idle = pointer
                .time_since_last_movement()
                .min(pointer.time_since_last_click());
            pointer.hover_pos().is_some_and(|pos| bounds.contains(pos))
                && (pointer.any_down() || idle < 1.6)
        });
        let pin = tools.with_max_x(tools.center().x);
        let close = tools.with_min_x(tools.center().x);
        let mut action = |rect: Rect, label: &str| {
            let button = ui
                .place(rect, Button::new("").min_size(rect.size()).frame(false))
                .accessible_name(label);
            if active {
                button
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(label)
            } else {
                button
            }
        };
        let toggle = action(pin, if pinned { "Unpin" } else { "Keep on top" });
        let dismiss = action(close, "Dock Hydra");
        if toggle.clicked() {
            self.controls.hydra_pinned.store(!pinned, Ordering::Relaxed);
            self.configure(frame);
        }
        if dismiss.clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        let visible = active || toggle.has_focus() || dismiss.has_focus();
        let opacity = ui
            .ctx()
            .animate_bool_with_time(surface.id.with("controls"), visible, 0.2);
        if opacity == 0. {
            return;
        }
        ui.multiply_opacity(opacity);
        let painter = ui.painter();
        let ink = Color32::from_rgb(225, 231, 239);
        painter.rect_filled(tools, 4, Color32::from_rgb(24, 27, 34));
        for button in [toggle, dismiss] {
            if button.hovered() || button.has_focus() {
                painter.rect_filled(button.rect.shrink(2.), 3, Color32::from_rgb(52, 57, 69));
            }
        }
        let stroke = Stroke::new(
            1.5,
            if pinned {
                Color32::from_rgb(85, 214, 232)
            } else {
                ink
            },
        );
        let point = |x, y| pin.center() + vec2(x, y);
        painter.line_segment([point(-4., -6.), point(4., -6.)], stroke);
        painter.line(
            vec![
                point(-3., -6.),
                point(-3., -1.),
                point(-5., 2.),
                point(5., 2.),
                point(3., -1.),
                point(3., -6.),
            ],
            stroke,
        );
        painter.line_segment([point(0., 2.), point(0., 7.)], stroke);
        for sign in [-1., 1.] {
            let d = vec2(5., sign * 5.);
            painter.line_segment([close.center() - d, close.center() + d], (1.5, ink));
        }
        for length in [6., 11.] {
            let end = bounds.right_bottom() - vec2(5., 5.);
            painter.line_segment([end - vec2(length, 0.), end - vec2(0., length)], (1.5, ink));
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        if self.controls.hydra() == Hydra::Floating {
            self.controls.set_hydra(Hydra::Docked);
            self.monitor.visuals.hide();
        }
    }
}

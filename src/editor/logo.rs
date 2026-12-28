use egui::{Color32, Mesh, Painter, Pos2, Rect, Ui, pos2, vec2};
use rustel_runtime::ui_analysis::{ANALYSIS_INPUT_SAMPLES, UI_SPECTRUM_BINS, UiAudioAnalyzer};

use super::Palette;
use crate::visuals::Visuals;

const LOGO: [&[u8; 80]; 18] = [
    b"......BBBBBBB...................................................................",
    b"....BB.......BB.................................................................",
    b"...BB.........BB................................................................",
    b"..BB..SSSSSSS..BB...............................................................",
    b"..B..SSSSSSSSS..B...........######...##...##...######..#######..#######..##.....",
    b".B..SSSSSSSSSSS..B..........#######..##...##..#######..#######..#######..##.....",
    b".B..SSSSSSSSSSS..B..........##...##..##...##..##.........##.....##.......##.....",
    b".BB.SSSSSSSSSSS.BB..........##...##..##...##..##.........##.....##.......##.....",
    b"BBB.SSSSSSSSSSS.BBB.........##...##..##...##..######.....##.....######...##.....",
    b"BBB.SS..SSS..SS.BBB.........######...##...##...######....##.....######...##.....",
    b"BBB.S...SSS...S.BBB.........#####....##...##.......##....##.....##.......##.....",
    b"BBB.S...SSS...S.BBB.........##.###...##...##.......##....##.....##.......##.....",
    b".BB.SSSSS.SSSSS.BB..........##..###..#######..#######....##.....#######..#######",
    b".BB.SSSS...SSSS.BB..........##...##...#####...######.....##.....#######..#######",
    b"......SSSSSSS...................................................................",
    b"......SSSSSSS...................................................................",
    b"......S.S.S.S...................................................................",
    b"......S.S.S.S...................................................................",
];

const WIDTH: usize = LOGO[0].len() * 3 / 2;

#[derive(Default, Clone, Copy)]
struct Column {
    spectrum: [f32; 2],
    wave: f32,
}

pub(super) struct Logo {
    progress: f32,
    first: usize,
    end: usize,
    analyzer: Option<UiAudioAnalyzer>,
    columns: [Column; WIDTH],
}

impl Default for Logo {
    fn default() -> Self {
        Self {
            progress: 0.,
            first: 0,
            end: 0,
            analyzer: None,
            columns: [Column::default(); WIDTH],
        }
    }
}

impl Logo {
    pub fn reset(&mut self, visuals: &Visuals) {
        self.progress = 0.;
        self.first = visuals.cursor();
        self.end = self.first;
        self.columns.fill(Column::default());
    }

    pub fn paint(&mut self, ui: &Ui, p: Palette, visuals: &Visuals, running: bool) {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        let step = dt / 0.38;
        if running {
            self.progress = (self.progress + step).min(1.);
            self.update(visuals);
        } else {
            self.first = visuals.cursor();
            if self.progress > 0. {
                self.progress = (self.progress - step).max(0.);
                if self.progress == 0. {
                    self.columns.fill(Column::default());
                }
            }
        }
        if self.progress > 0. && self.progress < 1. {
            ui.ctx().request_repaint();
        }
        let bounds = ui.max_rect();
        let origin = pos2(bounds.left() + 14., bounds.center().y);
        let painter = ui.painter();
        if self.progress < 0.7 {
            mark(painter, origin, p, self.progress);
        }
        if self.progress > 0. {
            self.spectrum(painter, origin, p);
        }
    }

    fn update(&mut self, visuals: &Visuals) {
        let end = visuals.cursor();
        let rate = visuals.sample_rate() as f32;
        if end == self.end || rate == 0. {
            return;
        }
        let mut channels = [[0.; ANALYSIS_INPUT_SAMPLES]; 2];
        let frames = visuals.stereo(self.first, end);
        let start = ANALYSIS_INPUT_SAMPLES - frames.len();
        for (i, [left, right]) in frames.enumerate() {
            channels[0][start + i] = left;
            channels[1][start + i] = right;
        }
        let elapsed = end.wrapping_sub(self.end) as f32 / rate;
        self.end = end;
        let analyzer = self.analyzer.get_or_insert_with(UiAudioAnalyzer::new);
        let [left, right] = channels.each_ref().map(|channel| analyzer.analyze(channel));
        let decay = (-elapsed * 4.8).exp();
        let hz_per_bin = rate / (2. * UI_SPECTRUM_BINS as f32);
        let range = (1. + 18000_f32.min(rate * 0.5) / 150.).ln();
        let mut low = 0.;
        for (i, column) in self.columns.iter_mut().enumerate() {
            let x = (i + 1) as f32 / WIDTH as f32;
            let high = (x * range).exp_m1() * 150. / hz_per_bin;
            for (height, frame) in column.spectrum.iter_mut().zip([&left, &right]) {
                let db = magnitude(&frame.spectrum, low, high);
                let target = ((db + 70. + 12. * x) / 71.).clamp(0., 1.);
                *height = target.max(*height * decay);
            }
            low = high;
            let at = ANALYSIS_INPUT_SAMPLES - 16 * (WIDTH - i);
            let mid = channels
                .iter()
                .map(|channel| channel[at..at + 16].iter().sum::<f32>())
                .sum::<f32>()
                / 32.;
            column.wave = mid / (0.17 + mid.abs());
        }
    }

    fn spectrum(&self, painter: &Painter, origin: Pos2, p: Palette) {
        let mut mesh = Mesh::default();
        mesh.reserve_vertices(WIDTH * 7);
        mesh.reserve_triangles((WIDTH - 1) * 12);
        for (i, column) in self.columns.iter().enumerate() {
            let phase = phase(self.progress, i as f32);
            if phase < 0.45 {
                break;
            }
            let taper = smooth(i.min(WIDTH - i - 1) as f32 / 8.);
            let gain = smooth((phase - 0.32) / 0.68) * taper;
            let center = origin + vec2(i as f32, 0.5 - column.wave * 7. * gain);
            let [l, r] = column.spectrum.map(|height| 18. * height * gain);
            let ink = p.panel.lerp_to_gamma(
                p.fg,
                smooth((phase - 0.27) * 4.) * (0.54 + column.wave.abs()).min(1.),
            );
            let mut point = |y, color| mesh.colored_vertex(center + vec2(0., y), color);
            let core = p.panel.lerp_to_gamma(p.accent, 0.19);
            point(-l - 1.65, p.panel);
            point(-l - 0.85, p.panel.lerp_to_gamma(p.accent, l.min(1.)));
            point(-0.8, core);
            point(0., ink);
            point(0.8, core);
            point(r + 0.85, p.panel.lerp_to_gamma(p.purple, r.min(1.)));
            point(r + 1.65, p.panel);
            if i > 0 {
                let start = (i as u32 - 1) * 7;
                for a in start..start + 6 {
                    mesh.add_triangle(a, a + 1, a + 7);
                    mesh.add_triangle(a + 7, a + 1, a + 8);
                }
            }
        }
        painter.add(mesh);
    }
}

fn phase(progress: f32, x: f32) -> f32 {
    ((progress - 0.30 * x / WIDTH as f32) / 0.70).clamp(0., 1.)
}

fn magnitude(bins: &[f32], low: f32, high: f32) -> f32 {
    let center = ((low + high) * 0.5 - 0.5).max(0.);
    let first = (center as usize).min(bins.len() - 1);
    let last = (first + 1).min(bins.len() - 1);
    let peak = egui::lerp(bins[first]..=bins[last], center.fract());
    let start = (low.round() as usize).min(bins.len());
    let end = (high.round() as usize).min(bins.len());
    bins[start..end].iter().copied().fold(peak, f32::max)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mark(painter: &Painter, origin: Pos2, p: Palette, progress: f32) {
    let mut mesh = Mesh::default();
    for x in 0..LOGO[0].len() {
        let height = 1. - smooth(phase(progress, x as f32 * 1.5) * 1.95);
        if height == 0. {
            continue;
        }
        let point = |col: usize, row: usize| {
            (origin + vec2(col as f32, (row as f32 - 9.) * height) * 1.5).round()
        };
        let mut y = 0;
        for run in LOGO.chunk_by(|a, b| a[x] == b[x]) {
            let start = y;
            y += run.len();
            let color = match run[0][x] {
                b'.' => continue,
                b'B' => p.purple,
                b'S' => p.accent,
                _ => p.fg,
            };
            mesh.add_colored_rect(Rect::from_min_max(point(x, start), point(x + 1, y)), color);
        }
    }
    painter.add(mesh);
}

pub(super) fn tzfm(ui: &mut egui::Ui) {
    let color = Color32::from_rgb(0xfe, 0xf8, 0xe6);
    let (rect, response) = ui.allocate_exact_size(vec2(54., 19.), egui::Sense::hover());
    response.accessible_name("tzfm");
    let mut mesh = Mesh::default();
    ui.painter().rect_filled(rect, 0, Color32::BLACK);
    let point =
        |x: u16, y: u16| (rect.min + vec2(5., 4.) + vec2(f32::from(x), f32::from(y)) / 7.).round();
    for (x, y, w, h) in [
        (13, 1, 14, 15),
        (0, 16, 45, 12),
        (13, 28, 14, 28),
        (13, 56, 32, 6),
        (20, 62, 25, 6),
        (64, 16, 52, 12),
        (94, 28, 15, 7),
        (86, 35, 16, 7),
        (79, 42, 15, 7),
        (72, 49, 15, 7),
        (64, 56, 52, 12),
        (146, 0, 29, 7),
        (139, 7, 36, 5),
        (139, 12, 14, 9),
        (130, 21, 41, 12),
        (139, 33, 14, 23),
        (130, 56, 35, 12),
        (188, 16, 23, 6),
        (218, 16, 17, 6),
        (188, 22, 54, 6),
        (188, 28, 13, 40),
        (208, 28, 14, 40),
        (228, 28, 14, 40),
        (254, 62, 50, 13),
    ] {
        mesh.add_colored_rect(Rect::from_min_max(point(x, y), point(x + w, y + h)), color);
    }
    ui.painter().add(mesh);
}

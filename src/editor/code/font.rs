use std::path::PathBuf;
use std::sync::{Arc, LazyLock, OnceLock};

use egui::{ComboBox, FontData, FontDefinitions, FontFamily, FontId, Ui};

use super::{Language, Palette, highlight};
use crate::settings::{CodeFont, Theme};

const SIZES: std::ops::RangeInclusive<u8> = 11..=26;

struct Face {
    name: &'static str,
    family: FontFamily,
    path: PathBuf,
    data: OnceLock<Option<Arc<FontData>>>,
}

static INSTALLED: LazyLock<Vec<Face>> = LazyLock::new(|| {
    #[cfg(windows)]
    let root = match std::env::var_os("SystemRoot").map(PathBuf::from) {
        Some(root) if root.is_absolute() => root.join("Fonts"),
        _ => return Vec::new(),
    };
    #[cfg(windows)]
    let candidates = [
        ("Cascadia Mono", "CascadiaMono.ttf"),
        ("Consolas", "consola.ttf"),
        ("Lucida Console", "lucon.ttf"),
        ("Courier New", "cour.ttf"),
    ];
    #[cfg(target_os = "macos")]
    let root = PathBuf::from("/System/Library/Fonts");
    #[cfg(target_os = "macos")]
    let candidates = [
        ("Menlo", "Menlo.ttc"),
        ("Monaco", "Monaco.ttf"),
        ("Courier New", "Supplemental/Courier New.ttf"),
        ("Andale Mono", "Supplemental/Andale Mono.ttf"),
    ];
    #[cfg(target_os = "linux")]
    let root = PathBuf::from("/usr/share/fonts");
    #[cfg(target_os = "linux")]
    let candidates = [
        ("DejaVu Sans Mono", "truetype/dejavu/DejaVuSansMono.ttf"),
        (
            "DejaVu Sans Mono",
            "dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
        ),
        ("DejaVu Sans Mono", "TTF/DejaVuSansMono.ttf"),
        (
            "Liberation Mono",
            "truetype/liberation2/LiberationMono-Regular.ttf",
        ),
        (
            "Liberation Mono",
            "truetype/liberation/LiberationMono-Regular.ttf",
        ),
        (
            "Liberation Mono",
            "liberation-mono/LiberationMono-Regular.ttf",
        ),
        ("Ubuntu Mono", "truetype/ubuntu/UbuntuMono-R.ttf"),
        ("Noto Sans Mono", "truetype/noto/NotoSansMono-Regular.ttf"),
    ];
    let mut found = Vec::<Face>::new();
    for (name, file) in candidates {
        let path = root.join(file);
        if path.is_file() && !found.iter().any(|face| face.name == name) {
            found.push(Face {
                name,
                family: FontFamily::Name(name.into()),
                path,
                data: OnceLock::new(),
            });
        }
    }
    found
});

impl Face {
    fn load(&self) -> Option<Arc<FontData>> {
        let data = FontData::from_owned(std::fs::read(&self.path).ok()?);
        let probe = data.clone();
        let provider = move |_: &egui::FallbackRequest<'_>| {
            Some(egui::FontInsert::new("probe", probe.clone(), Vec::new()))
        };
        let mut fonts = egui::epaint::Fonts::new(Default::default(), FontDefinitions::empty())
            .with_font_providers(vec![Arc::new(provider)]);
        fonts
            .has_glyph(&FontId::monospace(15.), 'a')
            .then(|| Arc::new(data))
    }
}

fn selected(font: &CodeFont, theme: Theme) -> Option<&'static Face> {
    let names: &[&str] = match font.family.as_deref() {
        Some(name) => &[name],
        None => match theme {
            Theme::Dark => &[],
            Theme::Dusk | Theme::Iris => {
                &["Cascadia Mono", "Menlo", "Ubuntu Mono", "DejaVu Sans Mono"]
            }
            Theme::Light | Theme::Pine => &["Consolas", "Monaco", "DejaVu Sans Mono"],
            Theme::Ember => &["Lucida Console", "Andale Mono", "Noto Sans Mono"],
            Theme::Parchment => &["Courier New", "Liberation Mono"],
        },
    };
    names.iter().find_map(|name| {
        INSTALLED
            .iter()
            .find(|face| face.name == *name && !matches!(face.data.get(), Some(None)))
    })
}

pub(super) fn resolve(ui: &Ui, font: &CodeFont, theme: Theme) -> FontId {
    let size = f32::from(font.size.clamp(*SIZES.start(), *SIZES.end()));
    let Some(face) = selected(font, theme) else {
        return FontId::monospace(size);
    };
    let ctx = ui.ctx();
    if ctx.fonts(|fonts| fonts.definitions().families.contains_key(&face.family)) {
        return FontId::new(size, face.family.clone());
    }
    if let Some(data) = face.data.get_or_init(|| face.load()) {
        let mut definitions = ctx.fonts(|fonts| fonts.definitions().clone());
        let mut chain = definitions.families[&FontFamily::Monospace].clone();
        chain.insert(0, face.name.to_owned());
        definitions
            .font_data
            .insert(face.name.to_owned(), Arc::clone(data));
        definitions.families.insert(face.family.clone(), chain);
        ctx.set_fonts(definitions);
        ctx.request_repaint();
    }
    FontId::monospace(size)
}

pub(in crate::editor) fn picker(ui: &mut Ui, font: &mut CodeFont, theme: Theme, p: Palette) {
    ui.horizontal(|ui| controls(ui, font, theme));
    ui.add_space(5.);
    let preview = highlight(
        r#"note("c3 [eb3 g3]").lpf(1200)"#,
        ui.available_width(),
        p,
        Language::Strudel,
        None,
        &resolve(ui, font, theme),
    );
    ui.add(egui::Label::new(preview).selectable(false));
}

fn controls(ui: &mut Ui, font: &mut CodeFont, theme: Theme) {
    let current = selected(font, theme).map_or("Hack", |face| face.name);
    ComboBox::from_id_salt("code-font")
        .width(136.)
        .truncate()
        .selected_text(if font.family.is_none() {
            format!("Auto · {current}")
        } else {
            current.to_owned()
        })
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(font.family.is_none(), "Theme default")
                .clicked()
            {
                font.family = None;
            }
            let names = INSTALLED
                .iter()
                .filter(|face| !matches!(face.data.get(), Some(None)))
                .map(|face| face.name);
            for name in std::iter::once("Hack").chain(names) {
                if ui
                    .selectable_label(font.family.as_deref() == Some(name), name)
                    .clicked()
                {
                    font.family = Some(name.to_owned());
                }
            }
        })
        .response
        .accessible_name("Code font");
    font.size = font.size.clamp(*SIZES.start(), *SIZES.end());
    ComboBox::from_id_salt("code-size")
        .width(64.)
        .selected_text(font.size.to_string())
        .show_ui(ui, |ui| {
            ui.spacing_mut().interact_size.y = 20.;
            for size in SIZES {
                ui.selectable_value(&mut font.size, size, size.to_string());
            }
        })
        .response
        .accessible_name("Code font size");
}

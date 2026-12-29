pub(crate) mod samples;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, RwLock},
};

use rustel_engine::SessionConfig;
use rustel_runtime::{
    ScoreImportAccess, SourceRule, config_dir, import_origin, replace_file_bytes,
    samples::SampleLibrary,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Theme {
    #[default]
    Dark,
    Light,
    Dusk,
    Pine,
    Ember,
    Iris,
    Parchment,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Events {
    #[default]
    Fade,
    Solid,
    Off,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub theme: Theme,
    pub code_font: CodeFont,
    pub vim: bool,
    pub no_wrap: bool,
    pub live_edit: bool,
    pub events: Events,
    pub library: Library,
    #[serde(skip)]
    pub rejected: Vec<Permission>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct CodeFont {
    pub family: Option<String>,
    pub size: u8,
}

impl Default for CodeFont {
    fn default() -> Self {
        Self {
            family: None,
            size: 15,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Library {
    #[serde(alias = "banks", deserialize_with = "sample_packs")]
    pub packs: Vec<String>,
    pub imports: Vec<samples::Source>,
    pub folder: String,
    pub sources: String,
    pub scripts: String,
    pub origins: String,
    pub orchestra_folder: String,
    pub orchestras: String,
    pub approved_csound: BTreeMap<String, String>,
}

fn shipped_packs() -> Vec<String> {
    SampleLibrary::default_sources()
        .iter()
        .map(|source| source.name.clone())
        .collect()
}

impl Default for Library {
    fn default() -> Self {
        Self {
            packs: shipped_packs(),
            imports: Vec::new(),
            folder: String::new(),
            sources: String::new(),
            scripts: String::new(),
            origins: String::new(),
            orchestra_folder: String::new(),
            orchestras: String::new(),
            approved_csound: BTreeMap::new(),
        }
    }
}

fn sample_packs<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Packs {
        All(bool),
        Names(Vec<String>),
    }
    Ok(match Packs::deserialize(deserializer)? {
        Packs::All(true) => shipped_packs(),
        Packs::All(false) => Vec::new(),
        Packs::Names(names) => names,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Permission {
    Pack(String),
    Script(String),
    Samples(String),
    Orchestra(String),
    OrchestraFolder,
    Csound { digest: String, name: String },
    ScriptFolder,
    SampleFolder,
}

impl Permission {
    pub fn builtins() -> Self {
        Self::Csound {
            digest: "builtins".into(),
            name: "Csound · built-in instruments".into(),
        }
    }

    pub fn target(&self) -> &str {
        match self {
            Self::Pack(name) | Self::Script(name) | Self::Samples(name) | Self::Orchestra(name) => {
                name
            }
            Self::OrchestraFolder => "Local .orc folder",
            Self::Csound { name, .. } => name,
            Self::ScriptFolder => "Folder for ./ imports",
            Self::SampleFolder => "Local sample folder",
        }
    }

    pub fn is_folder(&self) -> bool {
        matches!(
            self,
            Self::ScriptFolder | Self::SampleFolder | Self::OrchestraFolder
        )
    }

    pub fn list(&self) -> List {
        match self {
            Self::Pack(_) | Self::Samples(_) | Self::SampleFolder => List::Samples,
            Self::Script(_) | Self::ScriptFolder => List::Imports,
            Self::Orchestra(_) | Self::OrchestraFolder | Self::Csound { .. } => List::Orchestras,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum List {
    Samples,
    Imports,
    Orchestras,
}

impl List {
    pub fn folder(self, library: &Library) -> (Permission, &str) {
        match self {
            Self::Samples => (Permission::SampleFolder, &library.folder),
            Self::Imports => (Permission::ScriptFolder, &library.scripts),
            Self::Orchestras => (Permission::OrchestraFolder, &library.orchestra_folder),
        }
    }

    pub fn addresses(self, library: &Library) -> impl Iterator<Item = Permission> + '_ {
        let (saved, entry): (&str, fn(String) -> Permission) = match self {
            Self::Samples => (&library.sources, Permission::Samples),
            Self::Imports => (&library.origins, Permission::Script),
            Self::Orchestras => (&library.orchestras, Permission::Orchestra),
        };
        saved.split_whitespace().map(move |s| entry(s.to_owned()))
    }

    pub fn address(self, text: &str) -> Result<Permission, String> {
        let text = text.trim();
        if text.is_empty() || text.chars().any(char::is_whitespace) {
            return Err("Enter one address".into());
        }
        if self == Self::Samples {
            return SourceRule::parse(text).map(|rule| Permission::Samples(rule.to_string()));
        }
        let origin = if text.contains("://") {
            import_origin(text)?
        } else {
            import_origin(&format!("https://{text}"))?
        };
        Ok(if self == Self::Orchestras {
            Permission::Orchestra(origin)
        } else {
            Permission::Script(origin)
        })
    }
}
impl Permission {
    pub fn change(&self, settings: &mut Settings, allow: bool) {
        let library = &mut settings.library;
        let picked = if allow && self.is_folder() {
            let Some(folder) = rfd::FileDialog::new()
                .set_title(self.target())
                .pick_folder()
            else {
                return;
            };
            folder.display().to_string()
        } else {
            String::new()
        };
        if allow {
            settings.rejected.retain(|r| r != self);
        }
        let (list, source) = match self {
            Self::Pack(name) => {
                library.packs.retain(|pack| pack != name);
                if allow {
                    library.packs.push(name.clone());
                }
                return;
            }
            Self::Script(origin) => (&mut library.origins, origin),
            Self::Samples(rule) => (&mut library.sources, rule),
            Self::Orchestra(origin) => (&mut library.orchestras, origin),
            Self::Csound { digest, name } => {
                if allow {
                    library.approved_csound.insert(digest.clone(), name.clone());
                } else {
                    library.approved_csound.remove(digest);
                }
                return;
            }
            Self::ScriptFolder | Self::SampleFolder | Self::OrchestraFolder => {
                let path = match self {
                    Self::ScriptFolder => &mut library.scripts,
                    Self::OrchestraFolder => &mut library.orchestra_folder,
                    _ => &mut library.folder,
                };
                *path = picked;
                return;
            }
        };
        let mut entries: Vec<_> = list.split_whitespace().filter(|s| *s != source).collect();
        if allow {
            entries.push(source);
        }
        *list = entries.join(" ");
    }
}

impl Library {
    pub fn config(&self, rate: u32) -> Result<(SessionConfig, bool), String> {
        let mut config = SessionConfig::default().with_sample_rate(rate);
        for origin in self.origins.split_whitespace() {
            config.score_import_access.permit_origin(origin)?;
        }
        config
            .score_import_access
            .set_csound(!self.approved_csound.is_empty());
        let mut orchestra = ScoreImportAccess::denied();
        orchestra.restrict_orchestras(self.approved_csound.keys().cloned().collect());
        for origin in self.orchestras.split_whitespace() {
            orchestra.permit_origin(origin)?;
        }
        let root = Path::new(self.orchestra_folder.trim());
        if root.is_dir() {
            orchestra.permit_local_root(root)?;
        }
        config.orchestra_import_access = Some(orchestra);
        let scripts = Path::new(self.scripts.trim());
        let has_scripts = scripts.is_dir();
        if has_scripts {
            config.score_import_access.permit_script_root(scripts)?;
        }
        for source in self.sources.split_whitespace() {
            config.score_sample_access.permit_source(source)?;
        }
        let folder = Path::new(self.folder.trim());
        if folder.is_dir() {
            config.score_sample_access.permit_local_root(folder)?;
            config.set_folder = Some(folder.to_owned());
        }
        Ok((config, has_scripts))
    }
}

fn path() -> Result<PathBuf, String> {
    config_dir::canonical()
        .map(|folder| folder.join("plugin.json"))
        .ok_or_else(|| "No settings folder".into())
}

// Project state must never grant file or network access.
static GLOBAL: LazyLock<RwLock<Arc<Settings>>> = LazyLock::new(RwLock::default);

fn refresh(stored: &mut Arc<Settings>, file: &Path) -> Result<(), String> {
    let mut saved: Settings = match fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
        Err(e) => return Err(e.to_string()),
    };
    saved.rejected.clone_from(&stored.rejected);
    if saved != **stored {
        *stored = Arc::new(saved);
    }
    Ok(())
}

pub(crate) fn reload() -> Arc<Settings> {
    let mut stored = GLOBAL.write().expect("settings");
    if let Ok(file) = path() {
        let _ = refresh(&mut stored, &file);
    }
    Arc::clone(&stored)
}

pub(crate) fn current() -> Arc<Settings> {
    Arc::clone(&GLOBAL.read().expect("settings"))
}

pub(crate) fn save(previous: &Settings, next: Settings) -> Result<(), String> {
    next.library.config(48_000)?;
    let file = path()?;
    let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(file.with_extension("lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|e| e.to_string())?;
    let mut stored = GLOBAL.write().expect("settings");
    refresh(&mut stored, &file)?;
    if stored.as_ref() != previous {
        return Err("Settings changed in another instance. Reopen settings.".into());
    }
    replace_file_bytes(&file, "plugin", &bytes).map_err(|e| e.to_string())?;
    *stored = Arc::new(next);
    Ok(())
}

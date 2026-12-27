use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, RwLock},
};

use rustel_engine::SessionConfig;
use rustel_runtime::{config_dir, replace_file_bytes};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Theme {
    #[default]
    Dark,
    Light,
    Dusk,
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
    pub vim: bool,
    pub live_edit: bool,
    pub large_text: bool,
    pub events: Events,
    pub library: Library,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Library {
    pub banks: bool,
    pub folder: String,
    pub sources: String,
    pub scripts: String,
    pub origins: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Permission {
    Script(String),
    Samples(String),
    ScriptFolder,
    SampleFolder,
}

impl Permission {
    pub fn target(&self) -> &str {
        match self {
            Self::Script(origin) | Self::Samples(origin) => origin,
            Self::ScriptFolder => "Folder for ./ imports",
            Self::SampleFolder => "Local sample folder",
        }
    }

    pub fn is_folder(&self) -> bool {
        matches!(self, Self::ScriptFolder | Self::SampleFolder)
    }

    pub fn change(&self, library: &mut Library, allow: bool) {
        let (list, source) = match self {
            Self::Script(origin) => (&mut library.origins, origin),
            Self::Samples(rule) => (&mut library.sources, rule),
            Self::ScriptFolder | Self::SampleFolder => {
                let path = if *self == Self::ScriptFolder {
                    &mut library.scripts
                } else {
                    &mut library.folder
                };
                if !allow {
                    path.clear();
                } else if let Some(folder) = rfd::FileDialog::new()
                    .set_title(self.target())
                    .pick_folder()
                {
                    *path = folder.display().to_string();
                }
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
static GLOBAL: LazyLock<RwLock<Arc<Settings>>> = LazyLock::new(|| {
    let saved = path()
        .ok()
        .and_then(|file| fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    RwLock::new(Arc::new(saved))
});

pub(crate) fn current() -> Arc<Settings> {
    Arc::clone(&GLOBAL.read().expect("settings"))
}

pub(crate) fn save(previous: &Settings, next: Settings) -> Result<(), String> {
    next.library.config(48_000)?;
    let file = path()?;
    let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
    let mut stored = GLOBAL.write().expect("settings");
    if stored.as_ref() != previous {
        return Err("Settings changed in another instance. Reopen settings.".into());
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    replace_file_bytes(&file, "plugin", &bytes).map_err(|e| e.to_string())?;
    *stored = Arc::new(next);
    Ok(())
}

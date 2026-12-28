use std::collections::BTreeMap;
use std::path::Path;

use rustel_engine::voice::NATIVE_SYNTH_SOUNDS;
use rustel_runtime::samples::{SampleLibrary, SoundCategory, SoundOrigin};

pub(super) struct Bank {
    pub name: String,
    pub variants: usize,
    pub files: Vec<String>,
}

impl Bank {
    fn single(name: &str) -> Self {
        Self {
            name: name.into(),
            variants: 1,
            files: Vec::new(),
        }
    }

    pub fn family(&self) -> &str {
        self.name
            .split_once('_')
            .map_or(&self.name, |(prefix, _)| prefix)
    }
}

pub(super) struct Section {
    pub name: String,
    pub banks: Vec<Bank>,
}

pub(super) fn sections(library: Option<&SampleLibrary>) -> Vec<Section> {
    let mut groups = BTreeMap::<_, Vec<Bank>>::new();
    let mut has_kick = false;
    if let Some(library) = library {
        for entry in library.catalogue() {
            if entry.origin == SoundOrigin::Input {
                continue;
            }
            has_kick |= entry.name == "bd";
            let category = if entry.import.is_some() {
                SoundCategory::Score
            } else {
                entry.category
            };
            groups
                .entry((category, entry.import))
                .or_default()
                .push(Bank {
                    name: entry.name,
                    variants: entry.variants.max(1),
                    files: entry.variant_names,
                });
        }
    } else {
        groups.insert(
            (SoundCategory::Synth, None),
            NATIVE_SYNTH_SOUNDS
                .iter()
                .map(|s| Bank::single(s))
                .collect(),
        );
    }
    if !has_kick {
        groups
            .entry((SoundCategory::Drums, None))
            .or_default()
            .push(Bank::single("bd"));
    }
    groups
        .into_iter()
        .map(|((category, import), mut banks)| {
            let name = if let Some(spec) = import {
                let path = Path::new(spec.strip_prefix("local:").unwrap_or(&spec));
                if path.is_absolute() {
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                } else {
                    spec
                }
            } else if category == SoundCategory::Font {
                "GM".into()
            } else {
                let mut label = category.label().to_owned();
                label[..1].make_ascii_uppercase();
                label
            };
            banks.sort_unstable_by(|a, b| (a.family(), &a.name).cmp(&(b.family(), &b.name)));
            Section { name, banks }
        })
        .collect()
}

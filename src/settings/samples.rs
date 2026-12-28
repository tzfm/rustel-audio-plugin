use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rustel_engine::Session;
use rustel_runtime::{
    sample_fetch::web_address,
    samples::{GlobalSource, SampleLibrary, folder_of_spec, source_is_local, source_shortcut},
};
use serde::{Deserialize, Serialize};

use super::Library;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Source {
    pub spec: String,
    pub enabled: bool,
}

impl Source {
    pub fn is_local(&self) -> bool {
        source_is_local(&self.spec)
    }
}

impl Library {
    pub fn sample_source(spec: &str) -> Result<Source, String> {
        let spec = spec.trim();
        if let Some(folder) = folder_of_spec(spec) {
            if !Path::new(&folder).is_absolute() {
                return Err("Choose an absolute folder path".into());
            }
        } else if source_shortcut(spec).as_deref() != Some(spec) {
            let url = web_address(spec)?;
            if !url.username().is_empty() || url.password().is_some() {
                return Err("Use a sample URL without a user name or password".into());
            }
        }
        Ok(Source {
            spec: spec.to_owned(),
            enabled: true,
        })
    }

    pub fn enable_samples(&self, session: &mut Session) -> Result<(), String> {
        if self.packs.is_empty()
            && session.config().set_folder.is_none()
            && self.sources.is_empty()
            && self.imports.is_empty()
        {
            return Ok(());
        }
        let names: Vec<_> = self.packs.iter().map(String::as_str).collect();
        session
            .enable_sample_packs(&names)
            .map_err(|e| e.to_string())?;
        if !self.imports.is_empty()
            && let Some(library) = session.sample_library()
        {
            let sources: Vec<_> = self
                .imports
                .iter()
                .map(|source| GlobalSource {
                    spec: source.spec.clone(),
                    enabled: source.enabled,
                })
                .collect();
            library.set_import_policy(session.config().score_sample_access.clone());
            library.adopt_global_sources(&sources);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Target {
    Pack(String),
    Import(String),
    All,
}

#[derive(Default)]
pub(crate) struct Cache {
    connection: Mutex<Option<Connection>>,
}

#[derive(Default)]
struct Rows {
    values: Mutex<HashMap<Target, Progress>>,
    stop: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Progress {
    Loading,
    Unavailable,
    Partial(usize, usize),
    Caching,
    Cached,
}

struct Connection {
    library: Arc<SampleLibrary>,
    targets: Arc<[Target]>,
    rows: Arc<Rows>,
    worker: Option<(SyncSender<Target>, JoinHandle<()>)>,
}

pub(crate) struct Connected<'a>(&'a Cache);

impl Drop for Connected<'_> {
    fn drop(&mut self) {
        let connection = self.0.connection.lock().expect("cache").take();
        if let Some(connection) = connection
            && let Some((sender, handle)) = connection.worker
        {
            connection.rows.stop.store(true, Ordering::Relaxed);
            drop(sender);
            let _ = handle.join();
        }
    }
}

impl Cache {
    pub fn connect(
        &self,
        library: Option<&Arc<SampleLibrary>>,
        options: &Library,
    ) -> Connected<'_> {
        *self.connection.lock().expect("cache") = library.and_then(|library| {
            let packs = SampleLibrary::default_sources()
                .iter()
                .filter(|pack| options.packs.contains(&pack.name))
                .map(|pack| Target::Pack(pack.name.clone()));
            let imports = options
                .imports
                .iter()
                .filter(|s| s.enabled && !s.is_local())
                .map(|s| Target::Import(s.spec.clone()));
            let targets: Arc<[Target]> = packs.chain(imports).collect();
            (!targets.is_empty()).then(|| Connection {
                library: Arc::clone(library),
                targets,
                rows: Arc::default(),
                worker: None,
            })
        });
        Connected(self)
    }

    pub fn request(&self, target: Target) -> Result<(), String> {
        let mut active = self.connection.lock().expect("cache");
        let connection = active.as_mut().ok_or("Sample library is not ready")?;
        if target != Target::All && !connection.targets.contains(&target) {
            return Err("Sample source is not enabled".into());
        }
        connection
            .start()?
            .try_send(target)
            .map_err(|_| "Sample cache is busy".into())
    }

    pub fn status(&self, target: &Target) -> Option<Progress> {
        let mut active = self.connection.lock().expect("cache");
        let connection = active.as_mut()?;
        connection.start().ok()?;
        connection
            .rows
            .values
            .lock()
            .expect("cache rows")
            .get(target)
            .copied()
    }
}

impl Connection {
    fn start(&mut self) -> Result<&SyncSender<Target>, String> {
        if self.worker.is_none() {
            let (sender, rx) = mpsc::sync_channel(8);
            let library = Arc::clone(&self.library);
            let rows = Arc::clone(&self.rows);
            let targets = Arc::clone(&self.targets);
            let handle = thread::Builder::new()
                .name("rustel-cache".into())
                .spawn(move || cache(&library, &targets, &rows, rx))
                .map_err(|e| e.to_string())?;
            self.worker = Some((sender, handle));
        }
        Ok(&self.worker.as_ref().expect("started").0)
    }
}

fn cache(library: &SampleLibrary, targets: &[Target], rows: &Rows, requests: Receiver<Target>) {
    let mut requested = HashSet::new();
    let mut progress = vec![Progress::Loading; targets.len()];
    let mut epoch = None;
    loop {
        let now = library.settled_epoch();
        let changed = epoch.replace(now) != Some(now);
        let loading = library.manifests_pending() > 0;
        for (target, last) in targets.iter().zip(&mut progress) {
            if rows.stop.load(Ordering::Relaxed) {
                return;
            }
            let fetch = requested.contains(target);
            if !changed && !fetch && !matches!(last, Progress::Caching | Progress::Loading) {
                continue;
            }
            *last = target.measure(library, fetch, loading, &rows.stop);
            if *last != Progress::Loading {
                requested.remove(target);
            }
            rows.values
                .lock()
                .expect("cache rows")
                .insert(target.clone(), *last);
        }
        {
            let mut values = rows.values.lock().expect("cache rows");
            if progress.contains(&Progress::Caching) || !requested.is_empty() {
                values.insert(Target::All, Progress::Caching);
            } else if progress.iter().all(|&p| p == Progress::Cached) {
                values.insert(Target::All, Progress::Cached);
            } else {
                values.remove(&Target::All);
            }
        }
        match requests.recv_timeout(Duration::from_millis(400)) {
            Ok(wanted) => requested.extend(
                targets
                    .iter()
                    .filter(|t| wanted == Target::All || wanted == **t),
            ),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

impl Target {
    fn measure(
        &self,
        library: &SampleLibrary,
        fetch: bool,
        loading: bool,
        stop: &AtomicBool,
    ) -> Progress {
        let empty = if loading {
            Progress::Loading
        } else {
            Progress::Unavailable
        };
        let (_, files) = match self {
            Self::Pack(name) => {
                let Some(source) = SampleLibrary::default_sources()
                    .iter()
                    .find(|s| s.name == *name)
                else {
                    return Progress::Unavailable;
                };
                if fetch && library.cache_default_source(source).files == 0 {
                    return empty;
                }
                library.default_source_files(source)
            }
            Self::Import(spec) => {
                if fetch && library.cache_import_source(spec).files == 0 {
                    return empty;
                }
                library.import_source_files(spec)
            }
            Self::All => unreachable!(),
        };
        if files.is_empty() {
            return empty;
        }
        if library.pending_cache_of(&files) > 0 {
            return Progress::Caching;
        }
        let (current, _) =
            library.count_cached_urls(files.iter().take_while(|_| !stop.load(Ordering::Relaxed)));
        if current == files.len() {
            Progress::Cached
        } else {
            Progress::Partial(current, files.len())
        }
    }
}

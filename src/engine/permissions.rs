use rustel_engine::{SessionConfig, transpiler::script_imports};
use rustel_runtime::{
    LOCAL_FILES, ScoreSampleAccess, SourceRule, import_origin, lint,
    sample_fetch::web_address,
    samples::{SampleLibrary, source_shortcut},
    sounds,
};

use crate::settings::Permission;

pub(super) fn requested(
    source: &str,
    config: &SessionConfig,
    has_scripts: bool,
) -> Vec<Permission> {
    let mut pending = Vec::new();
    for spec in script_imports(source) {
        if spec.starts_with("./") {
            if !has_scripts {
                add(&mut pending, Permission::ScriptFolder);
            }
        } else if let Ok(url) = web_address(&spec)
            && url.username().is_empty()
            && url.password().is_none()
            && let Ok(origin) = import_origin(&url.origin().ascii_serialization())
            && !config.score_import_access.origins().contains(&origin)
        {
            add(&mut pending, Permission::Script(origin));
        }
    }
    if source.contains("samples") {
        let access = &config.score_sample_access;
        for call in sounds::samples_imports(source) {
            if let Some(spec) = call.spec {
                sample(&spec, access, &mut pending);
            } else if call.keys.is_some() {
                inline_map(&source[call.to..], access, &mut pending);
            } else if let Some(args) = source[call.to..].trim_start().strip_prefix('(')
                && let Some(text) = args.trim_start().strip_prefix('`')
                && let Some((spec, tail)) = text.split_once('`')
                && tail.trim_start().starts_with([')', ','])
                && !spec.contains("${")
            {
                sample(spec, access, &mut pending);
            }
        }
    }
    pending
}

fn add(pending: &mut Vec<Permission>, request: Permission) {
    if pending.len() < 32 && !pending.contains(&request) {
        pending.push(request);
    }
}

fn sample(spec: &str, access: &ScoreSampleAccess, pending: &mut Vec<Permission>) {
    if spec.starts_with(LOCAL_FILES) {
        if !access.has_local_root() {
            add(pending, Permission::SampleFolder);
        }
    } else if source_shortcut(spec).is_some() {
        // With no grants rustel stops before resolving repository pages and shorthands.
        if access.is_denied()
            && let Ok(probe) = SampleLibrary::load_default_sources_async(Some(&[]))
        {
            let _ = probe.look_up_samples_source(spec, access);
            refused_samples(access, pending);
        }
    } else if let Ok(url) = web_address(spec)
        && url.username().is_empty()
        && url.password().is_none()
        && let Some(rule) = SourceRule::folder_of(&url)
        && !access.sources().iter().any(|grant| grant.allows(&url))
    {
        add(pending, Permission::Samples(rule.to_string()));
    }
}

fn inline_map(text: &str, access: &ScoreSampleAccess, pending: &mut Vec<Permission>) {
    let code = lint::code_only(text);
    let args = &text[..code.find(')').unwrap_or(text.len())];
    for (at, _) in args.match_indices(['\'', '"', '`']) {
        let rest = &args[at + 1..];
        if ["https://", "http://", LOCAL_FILES]
            .iter()
            .any(|s| rest.starts_with(s))
            && lint::blanked_at(args, at) == Some(lint::Blanked::Text)
            && let Some(spec) = sounds::string_argument(&args[at..])
        {
            sample(&spec, access, pending);
        }
    }
}

pub(super) fn refused_samples(access: &ScoreSampleAccess, pending: &mut Vec<Permission>) {
    for rule in access.take_refused_sources() {
        let request = if rule == LOCAL_FILES {
            Permission::SampleFolder
        } else {
            Permission::Samples(rule)
        };
        add(pending, request);
    }
}

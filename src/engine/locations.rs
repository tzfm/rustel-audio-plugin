use std::{collections::HashMap, ops::Range};

use rustel_engine::transpiler::Language;
use rustel_supercollider::lexer::{self, Span, TokenKind};

use crate::pattern::Score;

pub(super) struct Locations {
    opening_quote: usize,
    instruments: Vec<Option<Span>>,
}

impl Locations {
    pub(super) fn new(score: &Score, synths: &[String]) -> Self {
        Self {
            opening_quote: usize::from(score.language == Language::Mini),
            instruments: if score.language == Language::SuperCollider {
                instruments(&score.text, synths)
            } else {
                Vec::new()
            },
        }
    }

    pub(super) fn ranges(
        &self,
        context: &[(usize, usize)],
        value: &serde_json::Value,
    ) -> impl Iterator<Item = Range<usize>> {
        let mut fallback = None;
        if context.is_empty()
            && !self.instruments.is_empty()
            && let Some(id) = value.get("sc_synth").and_then(|id| id.as_f64())
            && let Some(Some(span)) = self.instruments.get(id as usize)
        {
            fallback = Some(span.start..span.end);
        }
        context
            .iter()
            .map(|&(from, to)| {
                from.saturating_sub(self.opening_quote)..to.saturating_sub(self.opening_quote)
            })
            .chain(fallback)
    }
}

fn instruments(source: &str, synths: &[String]) -> Vec<Option<Span>> {
    let Ok(tokens) = lexer::tokenize(source) else {
        return Vec::new();
    };
    let mut plays = tokens.array_windows().filter_map(|[dot, method]| {
        (dot.kind == TokenKind::Dot
            && matches!(&method.kind, TokenKind::Ident(name) if name == "play"))
        .then_some(method.span)
    });
    let play = plays.next().filter(|_| plays.next().is_none());
    let mut names = HashMap::new();
    for [key, comma, value] in tokens.array_windows() {
        if matches!(&key.kind, TokenKind::Symbol(key) if key == "instrument")
            && comma.kind == TokenKind::Comma
            && let TokenKind::Symbol(name) | TokenKind::String(name) = &value.kind
        {
            names
                .entry(name)
                .and_modify(|span| *span = None)
                .or_insert(Some(value.span));
        }
    }
    synths
        .iter()
        .map(|name| names.get(name).copied().flatten().or(play))
        .collect()
}

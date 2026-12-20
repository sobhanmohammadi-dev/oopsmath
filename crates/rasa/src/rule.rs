//! One editable rule of the rulebook, as the game saves and sends it.

use serde::{Deserialize, Serialize};

use crate::{MAX_NAME_LENGTH, MAX_RULES, MAX_SOURCE_LENGTH};

fn enabled_by_default() -> bool {
    true
}

/// A rule of the rulebook: an id, a name a player can change, its Rasa source and whether it
/// is enabled. The source is parsed when the rule is checked, so the rulebook can keep a rule
/// that does not parse yet, with its error shown in the editor.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub source: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            source: String::new(),
            enabled: true,
        }
    }
}

impl Rule {
    /// A new, enabled rule.
    pub fn new(id: impl Into<String>, name: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            source: source.into(),
            enabled: true,
        }
    }

    /// The rule with clean fields: a non-empty id of at most 64 characters, a name and a source
    /// cut to their limits, and control characters other than line breaks and tabs left out.
    pub fn sanitized(mut self) -> Self {
        self.id = clean(&self.id, 64);
        if self.id.is_empty() {
            self.id = fallback_id(&self.source);
        }
        self.name = clean(&self.name, MAX_NAME_LENGTH);
        if self.name.is_empty() {
            self.name = "Rule".to_string();
        }
        self.source = clean(&self.source, MAX_SOURCE_LENGTH);
        self
    }
}

/// Keeps `text` without control characters, trimmed and cut to `limit` characters.
fn clean(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
        .take(limit)
        .collect::<String>()
        .trim()
        .to_string()
}

/// An id for a rule that has none, made from its source.
fn fallback_id(source: &str) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in source.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("rule-{hash:016x}")
}

/// Cleans a whole rulebook: the rules in order, with unique ids, at most [`MAX_RULES`] of them.
pub fn sanitize_rules(rules: Vec<Rule>) -> Vec<Rule> {
    let mut kept: Vec<Rule> = Vec::new();
    for rule in rules.into_iter().take(MAX_RULES) {
        let mut rule = rule.sanitized();
        let mut suffix = 2;
        let base = rule.id.clone();
        while kept.iter().any(|known| known.id == rule.id) {
            rule.id = format!("{base}-{suffix}");
            suffix += 1;
        }
        kept.push(rule);
    }
    kept
}

//! The rulebook of a world and the panels its rules show, built on the standalone `rasa` crate.
//!
//! A rule is a [`Rule`] (a Rasa source and a name). The server keeps the rules in `places.ron`
//! and sends the panels a rule opens to the clients as [`RulePanelSpec`]; a client answers with
//! a [`RulePanelResponse`]. The panels take their texts by language code, like the dummies, and
//! fall back to English.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use rasa::{
    parse, sanitize_rules, Host, Program, Rule, Value, MAX_NAME_LENGTH, MAX_RULES,
    MAX_SOURCE_LENGTH,
};

/// Texts by language code (`en`, `fr`, `pt`).
pub type PanelTexts = BTreeMap<String, String>;

/// The text of `texts` for `language`, or its English text when it has none. Empty when it has
/// neither.
pub fn localized<'a>(texts: &'a PanelTexts, language: &str) -> &'a str {
    texts
        .get(language)
        .filter(|text| !text.trim().is_empty())
        .or_else(|| texts.get("en").filter(|text| !text.trim().is_empty()))
        .map(String::as_str)
        .unwrap_or("")
}

/// The most characters a panel text keeps.
pub const PANEL_TEXT_LENGTH: usize = 2000;
/// The longest a small panel stays on screen, in seconds.
pub const MAX_SMALL_PANEL_SECONDS: f32 = 600.0;
/// The shortest duration of a small panel, in seconds.
pub const MIN_SMALL_PANEL_SECONDS: f32 = 0.5;

/// Cleans the texts of a panel: valid language codes, a limit on each text, no empty ones.
pub fn clean_texts(texts: PanelTexts) -> PanelTexts {
    texts
        .into_iter()
        .filter(|(language, _)| {
            !language.is_empty()
                && language.len() <= 16
                && language
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        .filter_map(|(language, text)| {
            let text: String = text
                .chars()
                .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
                .take(PANEL_TEXT_LENGTH)
                .collect();
            let text = text.trim().to_string();
            (!text.is_empty()).then_some((language, text))
        })
        .collect()
}

/// What a rule panel shows.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum RulePanelKind {
    /// A small panel in the corner of the screen, like a tutorial hint, for `seconds`.
    Small { texts: PanelTexts, seconds: f32 },
    /// A large panel in the middle of the screen, with a scrollable text and a button.
    Big {
        title: PanelTexts,
        body: PanelTexts,
        button: PanelTexts,
    },
    /// A large panel asking the player to type an answer.
    AskText {
        title: PanelTexts,
        body: PanelTexts,
        submit: PanelTexts,
    },
    /// A large panel where the player chooses a block from a list; an empty list offers every
    /// block of the game.
    ChooseBlock {
        title: PanelTexts,
        body: PanelTexts,
        blocks: Vec<String>,
    },
}

/// A panel a rule opened, with the id its answer names.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RulePanelSpec {
    pub id: u64,
    pub kind: RulePanelKind,
}

/// What a player answered to a rule panel.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum RulePanelResponse {
    /// The button of a large panel was pressed.
    Continue,
    /// The text typed in an input panel.
    Text(String),
    /// The block chosen in a block chooser, by its content name.
    Block(String),
}

impl RulePanelKind {
    /// Keeps the texts and limits clean: texts of valid language codes, a small panel's
    /// duration within bounds, a chooser's block names trimmed, lower-cased and unique.
    pub fn sanitized(self) -> Self {
        match self {
            RulePanelKind::Small { texts, seconds } => RulePanelKind::Small {
                texts: clean_texts(texts),
                seconds: if seconds.is_finite() {
                    seconds.clamp(MIN_SMALL_PANEL_SECONDS, MAX_SMALL_PANEL_SECONDS)
                } else {
                    5.0
                },
            },
            RulePanelKind::Big {
                title,
                body,
                button,
            } => RulePanelKind::Big {
                title: clean_texts(title),
                body: clean_texts(body),
                button: clean_texts(button),
            },
            RulePanelKind::AskText {
                title,
                body,
                submit,
            } => RulePanelKind::AskText {
                title: clean_texts(title),
                body: clean_texts(body),
                submit: clean_texts(submit),
            },
            RulePanelKind::ChooseBlock {
                title,
                body,
                blocks,
            } => {
                let mut kept: Vec<String> = Vec::new();
                for name in blocks {
                    let name: String = name
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(64)
                        .collect::<String>()
                        .trim()
                        .to_lowercase();
                    if !name.is_empty() && !kept.contains(&name) {
                        kept.push(name);
                    }
                }
                kept.truncate(64);
                RulePanelKind::ChooseBlock {
                    title: clean_texts(title),
                    body: clean_texts(body),
                    blocks: kept,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_fall_back_to_english_and_skip_the_empty_ones() {
        let mut texts = PanelTexts::new();
        texts.insert("en".into(), "Hello".into());
        texts.insert("fr".into(), "  ".into());
        assert_eq!(localized(&texts, "fr"), "Hello");
        assert_eq!(localized(&texts, "en"), "Hello");
        assert_eq!(localized(&PanelTexts::new(), "en"), "");
    }

    #[test]
    fn panel_texts_are_cleaned_and_a_small_panel_keeps_a_sane_duration() {
        let mut texts = PanelTexts::new();
        texts.insert("en".into(), "hi\u{7}".into());
        texts.insert("bad key".into(), "no".into());
        let panel = RulePanelKind::Small {
            texts,
            seconds: f32::NAN,
        }
        .sanitized();
        match panel {
            RulePanelKind::Small { texts, seconds } => {
                assert_eq!(texts.get("en").map(String::as_str), Some("hi"));
                assert!(!texts.contains_key("bad key"));
                assert_eq!(seconds, 5.0);
            }
            _ => panic!("a small panel stays small"),
        }
        let chooser = RulePanelKind::ChooseBlock {
            title: PanelTexts::new(),
            body: PanelTexts::new(),
            blocks: vec![" Stone ".into(), "stone".into(), "".into(), "Grass".into()],
        }
        .sanitized();
        match chooser {
            RulePanelKind::ChooseBlock { blocks, .. } => {
                assert_eq!(blocks, ["stone", "grass"]);
            }
            _ => panic!("a chooser stays a chooser"),
        }
    }
}

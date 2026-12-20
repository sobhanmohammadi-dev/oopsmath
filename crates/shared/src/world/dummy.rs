//! A dummy placed in the world: a player-like figure with a chosen skin, one of six animations
//! and a text shown on a board over its head in the language of the game. The server keeps what
//! each dummy is (`Places::dummies`), sends it with the decorations and opens the panel of the
//! dummy clicked; once saved the configuration is locked, and only a left click breaks it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::players::skin::PlayerSkin;

/// The longest text kept for one language of a dummy, in characters.
pub const DUMMY_TEXT_LENGTH: usize = 200;

/// What a dummy does, looping while it stands.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DummyAnimation {
    #[default]
    Idle,
    Wave,
    Bow,
    Cheer,
    Dance,
    Point,
}

impl DummyAnimation {
    pub const ALL: [DummyAnimation; 6] = [
        DummyAnimation::Idle,
        DummyAnimation::Wave,
        DummyAnimation::Bow,
        DummyAnimation::Cheer,
        DummyAnimation::Dance,
        DummyAnimation::Point,
    ];

    /// The name of its clip in `assets/graphics/dummy/animations.ron`, and of its key in the
    /// language files (`dummy.animation.<key>`).
    pub fn key(self) -> &'static str {
        match self {
            DummyAnimation::Idle => "idle",
            DummyAnimation::Wave => "wave",
            DummyAnimation::Bow => "bow",
            DummyAnimation::Cheer => "cheer",
            DummyAnimation::Dance => "dance",
            DummyAnimation::Point => "point",
        }
    }
}

/// What a dummy is: its skin, its animation, its texts by language code, and whether its
/// configuration was saved and locked.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DummyData {
    #[serde(default)]
    pub skin: PlayerSkin,
    #[serde(default)]
    pub animation: DummyAnimation,
    #[serde(default)]
    pub texts: BTreeMap<String, String>,
    #[serde(default)]
    pub locked: bool,
}

impl DummyData {
    /// The text shown for `language` (a code such as `en`, `fr`, `pt`), or English when that
    /// language has none, or nothing when the dummy has no text at all.
    pub fn text(&self, language: &str) -> &str {
        self.texts
            .get(language)
            .filter(|text| !text.trim().is_empty())
            .or_else(|| self.texts.get("en").filter(|text| !text.trim().is_empty()))
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Keeps a valid skin, and leaves out control characters, cuts each text to
    /// `DUMMY_TEXT_LENGTH` characters and drops the empty ones.
    pub fn sanitized(mut self) -> Self {
        self.skin = self.skin.validated();
        self.texts = self
            .texts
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
                    .filter(|c| *c == '\n' || !c.is_control())
                    .take(DUMMY_TEXT_LENGTH)
                    .collect();
                let text = text.trim().to_string();
                (!text.is_empty()).then_some((language, text))
            })
            .collect();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dummy_keeps_a_valid_skin_and_clean_texts_of_the_languages() {
        let data = DummyData {
            skin: PlayerSkin::BuiltIn("Miner".into()),
            animation: DummyAnimation::Wave,
            texts: BTreeMap::from([
                ("en".to_string(), "  Hello \u{7}world  ".to_string()),
                ("fr".to_string(), "Bonjour".to_string()),
                ("bad key".to_string(), "no".to_string()),
                ("pt".to_string(), "   ".to_string()),
            ]),
            locked: false,
        }
        .sanitized();
        assert_eq!(data.skin, PlayerSkin::BuiltIn("Miner".into()));
        assert_eq!(
            data.texts.get("en").map(String::as_str),
            Some("Hello world")
        );
        assert_eq!(data.texts.get("fr").map(String::as_str), Some("Bonjour"));
        assert!(!data.texts.contains_key("pt"));
        assert!(!data.texts.contains_key("bad key"));
        assert_eq!(data.text("fr"), "Bonjour");
        assert_eq!(data.text("pt"), "Hello world");
    }

    #[test]
    fn an_unknown_skin_becomes_the_default_one() {
        let data = DummyData {
            skin: PlayerSkin::BuiltIn("Nobody".into()),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(data.skin, PlayerSkin::default());
    }
}

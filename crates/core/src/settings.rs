// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cards::CardState;
use crate::grade::anki::AnkiMapping;
use crate::grade::anki::apps::AnkiApp;
use crate::library::fsutil::{read_json_or_default, write_json};
use crate::platform::Platform;

const JPDB_KEY: &str = "jpdb-key";
const JITEN_KEY: &str = "jiten-key";
const ANKI_KEY: &str = "anki-key";
const WANIKANI_TOKEN: &str = "wanikani-token";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewSource {
    #[default]
    None,
    Jpdb,
    Anki,
    // After Anki: the settings' segmented control is indexed by this order.
    #[serde(rename = "wanikani")]
    WaniKani,
    Jiten,
}

// Who finds the words in the text: the dictionaries on the device, jpdb.io, or jiten.moe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Parser {
    #[default]
    Device,
    Jpdb,
    Jiten,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub setup_done: bool,
    pub reviews: ReviewSource,
    #[serde(skip)]
    pub jpdb_key: String,
    pub jpdb_deck: String,
    pub jpdb_deck_name: String,
    #[serde(skip)]
    pub jiten_key: String,
    pub anki_url: String,
    #[serde(skip)]
    pub anki_key: String,
    pub anki: AnkiMapping,
    pub parser: Parser,
    #[serde(skip)]
    pub wanikani_token: String,
}

impl Settings {
    fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("settings.json")
    }

    pub fn load(platform: &dyn Platform) -> Self {
        let mut me: Settings = read_json_or_default(&Self::path(&platform.data_dir()));
        // Its decks aren't another app's.
        if AnkiApp::from_saved(&me.anki.app).is_none() {
            me.anki = AnkiMapping::default();
        }
        me.jpdb_key = platform.secret(JPDB_KEY).unwrap_or_default();
        me.jiten_key = platform.secret(JITEN_KEY).unwrap_or_default();
        me.anki_key = platform.secret(ANKI_KEY).unwrap_or_default();
        me.wanikani_token = platform.secret(WANIKANI_TOKEN).unwrap_or_default();
        me
    }

    pub fn save(&self, platform: &dyn Platform) -> Result<(), String> {
        write_json(&Self::path(&platform.data_dir()), self).map_err(|e| e.to_string())?;
        platform.set_secret(JPDB_KEY, self.jpdb_key.trim())?;
        platform.set_secret(JITEN_KEY, self.jiten_key.trim())?;
        platform.set_secret(ANKI_KEY, self.anki_key.trim())?;
        platform.set_secret(WANIKANI_TOKEN, self.wanikani_token.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::tempdir;

    #[test]
    fn a_page_file_from_before_palettes_loads_as_full() {
        let dir = tempdir("old-page");
        std::fs::write(dir.join("page.json"), r#"{"font_size": 31.0, "colours": "underline"}"#).unwrap();
        let page = PageSettings::load(&dir);
        assert_eq!((page.font_size, page.colours), (31.0, WordColours::Underline));
        assert_eq!(page.palette, WordPalette::Full);
        assert!(page.custom_colours.is_empty());
    }

    #[test]
    fn a_custom_palette_survives_a_restart() {
        let dir = tempdir("custom-page");
        let mut page = PageSettings { palette: WordPalette::Custom, ..PageSettings::default() };
        page.custom_colours.insert(CardState::NeverForget, Some([0x123456, 0xabcdef]));
        page.custom_colours.insert(CardState::Due, None);
        page.save(&dir).unwrap();
        assert_eq!(PageSettings::load(&dir), page);
    }

    #[test]
    fn settings_from_before_other_anki_apps_are_for_ankidroid() {
        let s: Settings =
            serde_json::from_str(r#"{"reviews": "anki", "anki": {"deck": "D", "note_type": "N", "word_field": "W"}}"#).unwrap();
        assert!(s.anki.is_set());
        assert_eq!(AnkiApp::from_saved(&s.anki.app).unwrap().package, "com.ichi2.anki");
    }

    #[test]
    fn keys_never_reach_the_file() {
        let s = Settings {
            jpdb_key: "secret-jpdb".into(),
            jiten_key: "secret-jiten".into(),
            anki_key: "secret-anki".into(),
            wanikani_token: "secret-wk".into(),
            jpdb_deck: "5".into(),
            ..Settings::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("secret"), "{json}");
        assert!(json.contains("\"5\""));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageTheme {
    System,
    Light,
    Sepia,
    Grey,
    Dark,
    #[default]
    Black,
    Ocean,
}

impl PageTheme {
    pub const ALL: [PageTheme; 7] =
        [PageTheme::System, PageTheme::Light, PageTheme::Sepia, PageTheme::Grey, PageTheme::Dark, PageTheme::Black, PageTheme::Ocean];

    pub fn label(self) -> &'static str {
        match self {
            PageTheme::System => "System",
            PageTheme::Light => "Light",
            PageTheme::Sepia => "Sepia",
            PageTheme::Grey => "Grey",
            PageTheme::Dark => "Dark",
            PageTheme::Black => "Black",
            PageTheme::Ocean => "Ocean",
        }
    }
}

// The book's furigana drawn always, never (taking no room), or faint until the word is looked up;
// or the dictionary's over every word with kanji, in place of the book's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Furigana {
    Show,
    Hide,
    Blur,
    #[default]
    Dictionary,
}

// English for the words with a kanji not read yet: none, small over the word where furigana go,
// or in place of the word's stem.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum English {
    #[default]
    Off,
    Above,
    InPlace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WordColours {
    Off,
    Underline,
    #[default]
    Text,
}

// Which colours the words get; `WordColours` says how they are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WordPalette {
    #[default]
    Full,
    Minimal,
    Custom,
}

impl WordPalette {
    pub const ALL: [WordPalette; 3] = [WordPalette::Full, WordPalette::Minimal, WordPalette::Custom];

    pub fn label(self) -> &'static str {
        match self {
            WordPalette::Full => "Full",
            WordPalette::Minimal => "Minimal",
            WordPalette::Custom => "Custom",
        }
    }
}

// The states changed in the custom palette: an RGB for light pages and one for dark pages, or
// None for plain ink. A state not here keeps its full colour.
pub type CustomColours = HashMap<CardState, Option<[u32; 2]>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Typeface {
    Serif,
    #[default]
    Sans,
}

// How the page looks. Kept apart from the reviews settings, which hold keys:
// these change with every slider step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSettings {
    pub theme: PageTheme,
    pub vertical: bool,
    pub font_size: f32,
    pub line_height: f32,
    pub margin: f32,
    // 0 lets a line fill the page.
    pub max_chars_per_line: u32,
    pub typeface: Typeface,
    pub furigana: Furigana,
    pub english: English,
    pub colours: WordColours,
    pub palette: WordPalette,
    pub custom_colours: CustomColours,
    pub tap_to_turn: bool,
    pub keep_awake: bool,
    // The page number and the percentage read, under the page.
    pub show_position: bool,
    pub open_last_on_launch: bool,
}

impl Default for PageSettings {
    fn default() -> Self {
        PageSettings {
            theme: PageTheme::Black,
            vertical: false,
            font_size: 28.0,
            line_height: 1.8,
            margin: 24.0,
            max_chars_per_line: 0,
            typeface: Typeface::Sans,
            furigana: Furigana::Dictionary,
            english: English::Off,
            colours: WordColours::Text,
            palette: WordPalette::Full,
            custom_colours: CustomColours::new(),
            tap_to_turn: false,
            keep_awake: true,
            show_position: false,
            open_last_on_launch: true,
        }
    }
}

impl PageSettings {
    fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("page.json")
    }

    pub fn load(data_dir: &Path) -> Self {
        read_json_or_default(&Self::path(data_dir))
    }

    pub fn save(&self, data_dir: &Path) -> std::io::Result<()> {
        write_json(&Self::path(data_dir), self)
    }
}

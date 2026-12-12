// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

pub mod merge;

use std::borrow::Cow;
use std::sync::Mutex;

use lindera::dictionary::load_fs_dictionary;
use lindera::mode::Mode;
use lindera::segmenter::Segmenter;

use serde::{Deserialize, Serialize};

use crate::cards::WordKey;
use crate::dict::jmdict::{Entry, Jmdict};
use crate::dict::{DictState, DictStore};
use crate::kana::{is_katakana, to_hiragana};
use merge::{Merged, Morph, merge};

// Bumped whenever `Finder::words` would split a text differently, or words carry more, so saved
// words are found again.
const WORDS_FORMAT: u32 = 3;
// The same for jpdb.io's and jiten.moe's words, apart: finding them again asks the service for
// the whole book.
const JPDB_WORDS_FORMAT: u32 = 2;
const JITEN_WORDS_FORMAT: u32 = 2;

// What saved words were found with: the extractor, this finder and its dictionaries.
pub fn words_tag(dict: &crate::dict::DictVersion) -> String {
    format!("{}-{WORDS_FORMAT}-{}-{}", crate::library::EXTRACT_VERSION, dict.jmdict, dict.ipadic)
}

// Words found by jpdb.io, which keeps them with their meanings.
pub fn jpdb_words_tag() -> String {
    format!("jpdb-{}-{JPDB_WORDS_FORMAT}", crate::library::EXTRACT_VERSION)
}

// Words found by jiten.moe, which keeps them with their meanings and reading index.
pub fn jiten_words_tag() -> String {
    format!("jiten-{}-{JITEN_WORDS_FORMAT}", crate::library::EXTRACT_VERSION)
}

// Who parses the text on a server: jpdb.io or jiten.moe.
#[derive(Clone)]
pub enum ParserClient {
    Jpdb(std::sync::Arc<crate::jpdb::JpdbClient>),
    Jiten(std::sync::Arc<crate::jiten::JitenClient>),
}

impl ParserClient {
    pub fn chapter_words(&self, chapter: &crate::text::Chapter) -> Result<Vec<Word>, String> {
        match self {
            ParserClient::Jpdb(c) => c.chapter_words(chapter).map_err(|e| e.to_string()),
            ParserClient::Jiten(c) => c.chapter_words(chapter).map_err(|e| e.to_string()),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            ParserClient::Jpdb(_) => "jpdb.io",
            ParserClient::Jiten(_) => "jiten.moe",
        }
    }

    pub fn words_tag(&self) -> String {
        match self {
            ParserClient::Jpdb(_) => jpdb_words_tag(),
            ParserClient::Jiten(_) => jiten_words_tag(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Word {
    pub start: usize,
    pub len: usize,
    pub spelling: String,
    pub reading: String,
    pub meanings: Vec<String>,
    // JMdict's part-of-speech tags, such as v5r or adj-i.
    pub pos: Vec<String>,
    pub jmdict_id: Option<u32>,
    // The reading of the JMdict entry the parser matched, as jiten.moe counts them (0 is the
    // main form); None when the finder or another parser found the word.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading_index: Option<u32>,
    // Readings over the kanji of the word as the text has it, at chars into it, when the parser
    // gave them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ruby: Vec<crate::text::Ruby>,
    // A name, of a person or a place.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub name: bool,
}

impl Word {
    pub fn key(&self) -> WordKey {
        WordKey(format!("{}|{}", self.spelling, self.reading))
    }

    pub fn is_name(&self) -> bool {
        self.name || self.pos.iter().any(|p| p.starts_with("name") || p == "n-pr")
    }
}

pub struct Finder {
    segmenter: Segmenter,
    jmdict: Mutex<Jmdict>,
}

impl Finder {
    // Every word of a chapter, at chapter offsets, without meanings: what the
    // reader colours and saves.
    pub fn chapter_words(&self, chapter: &crate::text::Chapter) -> Vec<Word> {
        let mut all = Vec::new();
        let mut start = 0;
        for b in &chapter.blocks {
            if let Some(t) = b.as_text() {
                all.extend(self.words(&t.text).into_iter().map(|mut w| {
                    w.start += start;
                    w.meanings = Vec::new();
                    w.pos = Vec::new();
                    w
                }));
            }
            start += b.char_len();
        }
        all
    }

    pub fn open(store: &DictStore) -> Result<Self, String> {
        match store.state() {
            DictState::Ready(_) => {}
            DictState::Unpacking(step) => return Err(format!("{step}…")),
            DictState::Missing => return Err("No dictionary is installed.".into()),
            DictState::Failed(e) => return Err(e),
        }
        let dictionary = load_fs_dictionary(&store.ipadic_dir()).map_err(|e| format!("The word finder can't load: {e}"))?;
        let jmdict = Jmdict::open(&store.jmdict_path()).map_err(|e| format!("The dictionary can't open: {e}"))?;
        Ok(Finder { segmenter: Segmenter::new(Mode::Normal, dictionary, None), jmdict: Mutex::new(jmdict) })
    }

    fn morphs(&self, text: &str) -> Vec<Morph> {
        let Ok(tokens) = self.segmenter.segment(Cow::Borrowed(text)) else { return Vec::new() };
        // Lindera counts bytes; the reader counts chars.
        let mut morphs = Vec::with_capacity(tokens.len());
        let mut chars_before = 0;
        let mut byte_at = 0;
        for mut t in tokens {
            chars_before += text[byte_at..t.byte_start].chars().count();
            let surface = t.surface.to_string();
            let len = surface.chars().count();
            let d = t.details();
            let field = |i: usize| d.get(i).filter(|v| **v != "*").map(|v| v.to_string()).unwrap_or_default();
            morphs.push(Morph {
                start: chars_before,
                len,
                pos: [field(0), field(1), field(2)],
                base: field(6),
                reading: field(7),
                surface,
            });
            chars_before += len;
            byte_at = t.byte_end;
        }
        morphs
    }

    // The dictionary's entry of a word found before, by its id.
    pub fn entry(&self, id: u32) -> Option<Entry> {
        self.jmdict.lock().unwrap_or_else(|e| e.into_inner()).entry(id)
    }

    pub fn words_of_kanji(&self, kanji: &[char], per: usize) -> Vec<(char, String)> {
        self.jmdict.lock().unwrap_or_else(|e| e.into_inner()).words_of_kanji(kanji, per)
    }

    pub fn word_at(&self, text: &str, at: usize) -> Option<Word> {
        let merged = merge(&self.morphs(text));
        let w = merged.into_iter().find(|w| (w.start..w.start + w.len).contains(&at))?;
        let jmdict = self.jmdict.lock().unwrap_or_else(|e| e.into_inner());
        Some(found(&jmdict, text, &w))
    }

    // The words worth a colour: particles, endings and symbols are left out.
    pub fn words(&self, text: &str) -> Vec<Word> {
        let merged = merge(&self.morphs(text));
        let jmdict = self.jmdict.lock().unwrap_or_else(|e| e.into_inner());
        merged
            .iter()
            .filter(|w| !matches!(w.pos.as_str(), "助詞" | "助動詞" | "記号" | ""))
            .filter(|w| text.chars().skip(w.start).take(w.len).any(is_japanese))
            .map(|w| found(&jmdict, text, w))
            .filter(|w| w.jmdict_id.is_some())
            .collect()
    }
}

fn is_japanese(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF66}'..='\u{FF9F}')
}

fn found(jmdict: &Jmdict, text: &str, w: &Merged) -> Word {
    let surface: String = text.chars().skip(w.start).take(w.len).collect();
    let reading = to_hiragana(&w.reading);
    let entry = lookup(jmdict, w, &surface, &reading);
    word(w, &surface, &reading, entry.as_ref())
}

fn lookup(jmdict: &Jmdict, w: &Merged, surface: &str, reading: &str) -> Option<Entry> {
    let base = w.base.as_str();
    let hint = (base == surface && !reading.is_empty()).then_some(reading);
    jmdict
        .lookup_as(base, hint, jmdict_pos(&w.pos))
        // JMdict has 勉強 (a noun taking する), not 勉強する.
        .or_else(|| base.strip_suffix("する").filter(|n| !n.is_empty()).and_then(|n| jmdict.lookup_as(n, None, &["vs"])))
        .or_else(|| (base != surface).then(|| jmdict.lookup(surface, None)).flatten())
}

fn jmdict_pos(ipadic: &str) -> &'static [&'static str] {
    match ipadic {
        "名詞" => &["n", "pn", "adj-no", "adj-na", "vs"],
        "動詞" => &["v"],
        "形容詞" => &["adj-i", "adj-ix"],
        "副詞" => &["adv"],
        "助詞" => &["prt"],
        "助動詞" => &["aux", "cop"],
        "連体詞" => &["adj-pn"],
        "接続詞" => &["conj"],
        "感動詞" => &["int"],
        "接頭詞" => &["pref"],
        _ => &[],
    }
}

fn word(w: &Merged, surface: &str, reading: &str, entry: Option<&Entry>) -> Word {
    let mut out = Word { start: w.start, len: w.len, spelling: w.base.clone(), name: w.proper, ..Word::default() };
    match entry {
        Some(e) => {
            out.spelling = e
                .kanji
                .iter()
                .find(|k| *k == &w.base)
                .or_else(|| e.kana.iter().find(|k| *k == &w.base))
                .or(e.kanji.first())
                .or(e.kana.first())
                .cloned()
                .unwrap_or_else(|| w.base.clone());
            let hint = if w.base == surface { reading } else { "" };
            out.reading = e.kana.iter().find(|k| *k == hint).or(e.kana.first()).cloned().unwrap_or_default();
            out.meanings = e.senses.clone();
            out.jmdict_id = Some(e.id);
            out.pos = e.pos.clone();
        }
        None => {
            out.reading = if reading.is_empty() && surface.chars().all(is_katakana) { to_hiragana(surface) } else { reading.to_owned() };
        }
    }
    out
}

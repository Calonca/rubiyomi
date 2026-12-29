// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

// Finds words with the word-parser crate, and gives its answers as the app's words.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use word_parser::{Kind, Parser, pos};

use crate::cards::WordKey;
use crate::dict::jmdict::{Entry, Jmdict};
use crate::dict::{DictState, DictStore};
use crate::furigana::{is_kanji, over_text};
use crate::text::Ruby;

// Bumped whenever the finder would split a text differently, or words carry more, so saved words
// are found again.
const WORDS_FORMAT: u32 = 2;

// What saved words were found with: the extractor, the finder and its dictionary.
pub fn words_tag(dict: &crate::dict::DictVersion) -> String {
    format!("new-{}-{WORDS_FORMAT}-{}", crate::library::EXTRACT_VERSION, dict.words)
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
    // Readings over the kanji of the word as the text has it, at chars into it, where they differ
    // from the dictionary form's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ruby: Vec<crate::text::Ruby>,
    // A name, of a person or a place.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub name: bool,
    // Only a particle or an ending: looked up like any word, but not counted among the words
    // known and unknown.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub grammar: bool,
    // From the dictionary form outwards: causative, passive, negative, past.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inflection: Vec<String>,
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
    parser: Parser,
    jmdict: Mutex<Jmdict>,
}

impl Finder {
    pub fn open(store: &DictStore) -> Result<Self, String> {
        match store.state() {
            DictState::Ready(_) => {}
            DictState::Unpacking(step) => return Err(format!("{step}…")),
            DictState::Missing => return Err("No dictionary is installed.".into()),
            DictState::Failed(e) => return Err(e),
        }
        let failed = |e: String| format!("The word finder can't load: {e}");
        let bytes = std::fs::read(store.words_path()).map_err(|e| failed(e.to_string()))?;
        let pack = word_parser::pack::Pack::load(bytes).map_err(failed)?;
        let parser = Parser::new(pack).map_err(failed)?;
        let jmdict = Jmdict::open(&store.jmdict_path()).map_err(|e| format!("The dictionary can't open: {e}"))?;
        Ok(Finder { parser, jmdict: Mutex::new(jmdict) })
    }

    // Every word of a chapter, at chapter offsets: what the reader colours and saves.
    pub fn chapter_words(&self, chapter: &crate::text::Chapter) -> Vec<Word> {
        let mut all = Vec::new();
        let mut start = 0;
        for b in &chapter.blocks {
            if let Some(t) = b.as_text() {
                all.extend(self.words(&t.text).into_iter().map(|w| Word { start: w.start + start, ..w }));
            }
            start += b.char_len();
        }
        all
    }

    // The words in the dictionary, particles and endings among them, without what only the card
    // shows: their meanings, parts of speech and inflection.
    pub fn words(&self, text: &str) -> Vec<Word> {
        let chars = Chars::of(text);
        self.parser.words(text).iter().filter(|w| w.is_listed()).map(|w| word(&self.parser, &chars, w)).collect()
    }

    pub fn word_at(&self, text: &str, at: usize) -> Option<Word> {
        let chars = Chars::of(text);
        let found = self.parser.words(text);
        let w = found.iter().find(|w| w.kind != Kind::Other && (chars.at(w.start)..chars.at(w.end)).contains(&at))?;
        let pack = &self.parser.pack;
        Some(Word {
            meanings: w.entry.map(|e| pack.gloss(e).lines().map(str::to_owned).collect()).unwrap_or_default(),
            pos: pos::names(w.entry.map_or(0, |e| pack.pos(e))).map(str::to_owned).collect(),
            inflection: w.inflection.clone(),
            ..word(&self.parser, &chars, w)
        })
    }

    // The dictionary's entry of a word found before, by its id.
    pub fn entry(&self, id: u32) -> Option<Entry> {
        self.jmdict.lock().unwrap_or_else(|e| e.into_inner()).entry(id)
    }

    pub fn words_of_kanji(&self, kanji: &[char], per: usize) -> Vec<(char, String)> {
        self.jmdict.lock().unwrap_or_else(|e| e.into_inner()).words_of_kanji(kanji, per)
    }
}

// The parser counts UTF-16 units; the reader counts chars.
struct Chars {
    text: Vec<char>,
    // The char each unit belongs to, and the end.
    of_unit: Vec<usize>,
}

impl Chars {
    fn of(text: &str) -> Self {
        let text: Vec<char> = text.chars().collect();
        let mut of_unit: Vec<usize> = text.iter().enumerate().flat_map(|(i, c)| std::iter::repeat_n(i, c.len_utf16())).collect();
        of_unit.push(text.len());
        Chars { text, of_unit }
    }

    fn at(&self, unit: usize) -> usize {
        self.of_unit.get(unit).copied().unwrap_or(self.text.len())
    }
}

fn word(parser: &Parser, chars: &Chars, w: &word_parser::Word) -> Word {
    let (start, end) = (chars.at(w.start), chars.at(w.end));
    let surface: String = chars.text[start..end].iter().collect();
    let tags = w.entry.map_or(0, |e| parser.pack.pos(e));
    let (spelling, reading) = parser.card(w).map_or_else(|| (w.lemma.clone(), w.lemma_reading.clone()), |c| (c.spelling, c.reading));
    // 来た reads き, 来る く; and the entry of 三匹 is 匹.
    let has_kanji = surface.chars().any(is_kanji);
    let here = if has_kanji { over_text(&surface, &surface, &w.reading) } else { Vec::new() };
    let ruby = if here.is_empty() || here == over_text(&surface, &spelling, &reading) { Vec::new() } else { here };
    Word {
        start,
        len: end - start,
        spelling,
        reading,
        jmdict_id: w.seq,
        ruby: ruby.into_iter().map(|(r, text)| Ruby { start: r.start as u32, len: r.len() as u32, text }).collect(),
        name: w.kind == Kind::Name,
        grammar: w.kind == Kind::Particle || is_grammar(tags),
        ..Word::default()
    }
}

// Nothing but a particle or an ending, or だ and です.
fn is_grammar(tags: u64) -> bool {
    tags != 0 && (tags & pos::COP != 0 || tags & !(pos::PRT | pos::AUX) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_and_endings_are_grammar_and_words_are_not() {
        for tags in [&["prt"][..], &["aux-v"], &["cop", "exp"]] {
            assert!(is_grammar(pos::bits(tags)), "{tags:?}");
        }
        for tags in [&["n"][..], &["adv", "prt"], &["v5r", "aux-v"]] {
            assert!(!is_grammar(pos::bits(tags)), "{tags:?}");
        }
    }

    #[test]
    fn places_count_chars_also_after_a_rare_kanji() {
        // 𠮟 takes two UTF-16 units.
        let chars = Chars::of("𠮟る。");
        assert_eq!([0, 2, 3, 4].map(|u| chars.at(u)), [0, 1, 2, 3]);
    }
}

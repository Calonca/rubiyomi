// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{GradeButton, GradeError, Grader, StateMap};
use crate::cards::CardState;
use crate::finder::Word;
use crate::jiten::{JitenClient, JitenError, Review, Vocabulary};
use crate::library::fsutil::{read_json_or_default, write_json};

const GRADES: [GradeButton; 4] = [
    GradeButton { label: "Again", value: 1 },
    GradeButton { label: "Hard", value: 2 },
    GradeButton { label: "Good", value: 3 },
    GradeButton { label: "Easy", value: 4 },
];

const NEVER_FORGET: &str = "Never forget";
const BLACKLIST: &str = "Blacklist";

impl From<JitenError> for GradeError {
    fn from(e: JitenError) -> Self {
        match e {
            JitenError::NoKey | JitenError::Auth => GradeError::Auth,
            JitenError::Offline => GradeError::Offline,
            JitenError::RateLimited => GradeError::RateLimited,
            JitenError::Api(message) => GradeError::Other(message),
        }
    }
}

// The states jiten.moe's answers come to.
pub const STATES: &[CardState] = &[
    CardState::NotInDeck,
    CardState::Due,
    CardState::Learning,
    CardState::Known,
    CardState::NeverForget,
    CardState::Redundant,
    CardState::Suspended,
    CardState::Blacklisted,
];

// jiten.moe's word id is the JMdict entry id, so words found offline are matched to
// the synced cards by it. A sync learns every card's state at once; the states are
// kept on the device for reading offline.
pub struct JitenGrader {
    client: JitenClient,
    synced: Mutex<HashMap<u32, Vec<Vocabulary>>>,
    path: PathBuf,
}

impl JitenGrader {
    pub fn new(client: JitenClient, data_dir: &Path) -> Self {
        let path = data_dir.join("jiten-cards.json");
        let synced = read_json_or_default(&path);
        JitenGrader { client, synced: Mutex::new(synced), path }
    }

    fn save(&self, map: &HashMap<u32, Vec<Vocabulary>>) {
        if let Err(e) = write_json(&self.path, map) {
            log::warn!("saving the jiten.moe cards: {e}");
        }
    }

    fn in_cards(&self, word: &Word) -> Option<Vocabulary> {
        let word_id = word.jmdict_id?;
        let synced = self.synced.lock().unwrap_or_else(|e| e.into_inner());
        let list = synced.get(&word_id)?;
        // The exact reading when the parser said it, else the spelling, else the first of the entry.
        list.iter()
            .find(|v| word.reading_index == Some(v.reading_index))
            .or_else(|| list.iter().find(|v| v.spelling == word.spelling))
            .or(list.first())
            .cloned()
    }

    fn ids(&self, word: &Word, sentence: &str) -> Result<Vocabulary, GradeError> {
        if let Some(v) = self.in_cards(word) {
            return Ok(v);
        }
        // The parser said the word's ids when it found it in the chapter.
        if let (Some(word_id), Some(reading_index)) = (word.jmdict_id, word.reading_index) {
            return Ok(Vocabulary { word_id, reading_index, spelling: word.spelling.clone(), reading: word.reading.clone(), state: None });
        }
        let found = self.client.parse(if sentence.is_empty() { &word.spelling } else { sentence })?;
        let by_id = word.jmdict_id.and_then(|id| found.iter().find(|p| p.word_id == id));
        let found = by_id.or_else(|| found.iter().find(|p| p.word_id != 0 && p.text == word.spelling));
        match found {
            Some(p) => Ok(Vocabulary {
                word_id: p.word_id,
                reading_index: p.reading_index,
                spelling: word.spelling.clone(),
                reading: word.reading.clone(),
                state: None,
            }),
            None => self
                .client
                .search(&word.spelling)?
                .into_iter()
                .find(|v| v.spelling == word.spelling)
                .ok_or_else(|| GradeError::Other(format!("jiten.moe doesn't know {}", word.spelling))),
        }
    }

    fn state_of(&self, v: &Vocabulary) -> Result<CardState, GradeError> {
        Ok(self.client.state_of(v)?.unwrap_or(CardState::NotInDeck))
    }

    // Otherwise the next colouring would undo what was just done.
    fn remember(&self, word: &Word, v: Vocabulary) {
        let mut synced = self.synced.lock().unwrap_or_else(|e| e.into_inner());
        let list = synced.entry(v.word_id).or_default();
        match list.iter_mut().find(|o| o.reading_index == v.reading_index) {
            Some(o) => o.state = v.state,
            None => list.push(Vocabulary { spelling: word.spelling.clone(), reading: word.reading.clone(), ..v }),
        }
    }

    fn done(&self, word: &Word, v: Vocabulary) -> Result<CardState, GradeError> {
        let state = self.state_of(&v)?;
        self.remember(word, Vocabulary { state: Some(state), ..v });
        Ok(state)
    }
}

impl Grader for JitenGrader {
    fn name(&self) -> &'static str {
        "jiten.moe"
    }

    fn grades(&self) -> &'static [GradeButton] {
        &GRADES
    }

    fn actions(&self) -> &'static [&'static str] {
        &[NEVER_FORGET, BLACKLIST]
    }

    fn link(&self, word: &Word) -> Option<(&'static str, String)> {
        Some(("Open on jiten.moe", crate::jiten::vocabulary_url(word)?))
    }

    fn deck_name(&self) -> Option<String> {
        None
    }

    // jiten.moe has no decks: a word added is a card.
    fn can_add(&self) -> bool {
        true
    }

    fn sync(&self, progress: &dyn Fn(usize, usize)) -> Result<(), GradeError> {
        progress(0, 1);
        let cards = self.client.cards()?;
        let mut map: HashMap<u32, Vec<Vocabulary>> = HashMap::new();
        for v in cards {
            map.entry(v.word_id).or_default().push(v);
        }
        let mut synced = self.synced.lock().unwrap_or_else(|e| e.into_inner());
        self.save(&map);
        *synced = map;
        progress(1, 1);
        Ok(())
    }

    fn states(&self, words: &[Word]) -> StateMap {
        words
            .iter()
            .filter(|w| w.jmdict_id.is_some())
            .map(|w| (w.key(), self.in_cards(w).map_or(CardState::NotInDeck, |v| v.state.unwrap_or(CardState::Unknown))))
            .collect()
    }

    // A sync holds every card, so the kanji of those studied are all there is to know.
    fn readable_kanji(&self) -> crate::gloss::Readable {
        let synced = self.synced.lock().unwrap_or_else(|e| e.into_inner());
        let studied = synced.values().flatten().filter(|v| v.state.is_some_and(crate::gloss::studied));
        crate::gloss::readable_of(studied.map(|v| v.spelling.as_str()))
    }

    fn refresh(&self, words: &[Word]) -> Result<(), GradeError> {
        // Every word jiten.moe could know, in a stable order so the answers line up. Asked for
        // all of them: a blacklisted or never-forget word may not be a card the sync lists.
        let mut ids: Vec<(u32, u32)> = words.iter().filter_map(|w| Some((w.jmdict_id?, w.reading_index.unwrap_or_default()))).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Ok(());
        }
        let mut states = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(200) {
            states.extend(self.client.lookup_states(chunk)?);
        }
        let mut synced = self.synced.lock().unwrap_or_else(|e| e.into_inner());
        for ((word_id, reading_index), state) in ids.into_iter().zip(states) {
            let Some(state) = state else { continue };
            let slot = synced.get_mut(&word_id).and_then(|l| l.iter_mut().find(|v| v.reading_index == reading_index));
            match slot {
                Some(slot) => slot.state = Some(state),
                // Not kept: every word of every chapter would be.
                None if state == CardState::NotInDeck => {}
                None => synced.entry(word_id).or_default().push(Vocabulary {
                    word_id,
                    reading_index,
                    spelling: String::new(),
                    reading: String::new(),
                    state: Some(state),
                }),
            }
        }
        self.save(&synced);
        Ok(())
    }

    fn grade(&self, word: &Word, value: u8, sentence: &str) -> Result<CardState, GradeError> {
        let v = self.ids(word, sentence)?;
        let review = match value {
            1 => Review::Again,
            2 => Review::Hard,
            3 => Review::Good,
            _ => Review::Easy,
        };
        self.client.review(&v, review)?;
        self.done(word, v)
    }

    fn add(&self, word: &Word, sentence: &str) -> Result<CardState, GradeError> {
        let v = self.ids(word, sentence)?;
        self.client.add(&v)?;
        self.done(word, v)
    }

    fn act(&self, word: &Word, action: &str, sentence: &str) -> Result<CardState, GradeError> {
        let state = match action {
            NEVER_FORGET => "neverForget-add",
            BLACKLIST => "blacklist-add",
            _ => return Err(GradeError::Other("not available".into())),
        };
        let v = self.ids(word, sentence)?;
        self.client.set_state(&v, state)?;
        self.done(word, v)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::http::{Mock, Response};
    use crate::testing::tempdir;

    // A hand-written jiten.moe: one card, 猫 (word id 100), learning; 犬 (300) blacklisted.
    fn server() -> std::sync::Arc<Mock> {
        Mock::new(|r| {
            let path = r.url.strip_prefix("https://api.jiten.moe/api/").unwrap_or_default();
            let body: Value = serde_json::from_str(&r.body).unwrap_or(Value::Null);
            let answer = match path {
                "user/vocabulary/cards" => {
                    json!([{ "wordId": 100, "readingIndex": 0, "wordText": "猫", "state": 1, "due": "2999-01-01T00:00:00Z" }])
                }
                "reader/parse" => json!({
                    "tokens": [[{ "wordId": 300, "readingIndex": 0, "start": 0, "end": 1, "length": 1, "conjugations": [] }]],
                    "vocabulary": [{ "wordId": 300, "readingIndex": 0, "spelling": "犬", "reading": "犬[いぬ]", "partsOfSpeech": ["noun"], "meaningsChunks": [["dog"]] }],
                }),
                "reader/lookup-vocabulary" => {
                    let states: Vec<Value> = body["words"]
                        .as_array()
                        .map(|l| {
                            l.iter()
                                .map(|w| match w[0].as_u64() {
                                    Some(300) => json!([3]),
                                    _ => json!([1]),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    json!({ "result": states })
                }
                p if p.ends_with("/known-state") => json!([1]),
                _ => Value::Null,
            };
            Ok(Response::ok(answer.to_string()))
        })
    }

    fn word(spelling: &str, reading: &str, id: u32) -> Word {
        Word { spelling: spelling.into(), reading: reading.into(), jmdict_id: Some(id), ..Word::default() }
    }

    // The colours page offers a colour for each listed state.
    #[test]
    fn every_state_jiten_gives_is_listed() {
        for v in 0..=7 {
            assert!(STATES.contains(&crate::jiten::known_state(v)), "known state {v}");
        }
        for v in 0..=6 {
            for due in [false, true] {
                assert!(STATES.contains(&crate::jiten::card_state(v, due)), "card state {v}");
            }
        }
    }

    #[test]
    fn a_sync_learns_the_cards_and_grades_stick() {
        let mock = server();
        let grader = JitenGrader::new(JitenClient::with_transport("k", mock.clone()), &tempdir("jiten-grade"));
        grader.sync(&|_, _| {}).unwrap();
        let cat = word("猫", "ねこ", 100);
        assert_eq!(grader.states(std::slice::from_ref(&cat))[&cat.key()], CardState::Learning);
        assert_eq!(grader.readable_kanji(), crate::gloss::readable_of(["猫"]), "the kanji of a card studied read");
        assert_eq!(grader.grade(&cat, 3, "").unwrap(), CardState::Learning);
        let dog = word("犬", "いぬ", 300);
        grader.add(&dog, "犬がいた。").unwrap();
        let bodies: Vec<(String, Value)> =
            mock.requests().iter().map(|r| (r.url.clone(), serde_json::from_str(&r.body).unwrap_or(Value::Null))).collect();
        let request = |end: &str| bodies.iter().find(|(u, _)| u.ends_with(end)).unwrap();
        assert_eq!(request("/srs/review").1, json!({ "wordId": 100, "readingIndex": 0, "rating": 3 }));
        assert!(request("/user/vocabulary/add/300/0").0.starts_with("https://api.jiten.moe/"));
        assert!(mock.requests().iter().all(|r| r.headers.contains(&("Authorization".into(), "ApiKey k".into()))));
        assert_eq!(grader.states(std::slice::from_ref(&dog))[&dog.key()], CardState::Learning, "the add sticks");
    }

    #[test]
    fn refresh_asks_the_chapter_words_states() {
        let mock = server();
        let grader = JitenGrader::new(JitenClient::with_transport("k", mock.clone()), &tempdir("jiten-refresh"));
        grader.sync(&|_, _| {}).unwrap();
        let cat = word("猫", "ねこ", 100);
        let dog = word("犬", "いぬ", 300);
        grader.add(&dog, "犬がいた。").unwrap();
        // The add's state sticks at once; the service's fresh state says otherwise.
        assert_eq!(grader.states(std::slice::from_ref(&dog))[&dog.key()], CardState::Learning);
        grader.refresh(&[cat.clone(), dog.clone()]).unwrap();
        let bodies: Vec<String> =
            mock.requests().iter().filter(|r| r.url.ends_with("reader/lookup-vocabulary")).map(|r| r.body.clone()).collect();
        assert_eq!(bodies.len(), 1);
        assert_eq!(serde_json::from_str::<Value>(&bodies[0]).unwrap()["words"], json!([[100, 0], [300, 0]]));
        assert_eq!(grader.states(std::slice::from_ref(&cat))[&cat.key()], CardState::Learning);
        assert_eq!(grader.states(std::slice::from_ref(&dog))[&dog.key()], CardState::Blacklisted, "the asked state won over the old one");
    }

    #[test]
    fn no_key_no_call() {
        let mock = server();
        let grader = JitenGrader::new(JitenClient::with_transport(" ", mock.clone()), &tempdir("jiten-nokey"));
        assert_eq!(grader.sync(&|_, _| {}), Err(GradeError::Auth));
        assert!(mock.requests().is_empty());
    }
}

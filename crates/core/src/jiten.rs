// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::cards::CardState;
use crate::http::{self, Request, Transport};

const BASE: &str = "https://api.jiten.moe/api/";

// jiten.moe's word ids are JMdict's.
pub fn vocabulary_url(word: &crate::finder::Word) -> Option<String> {
    Some(format!("https://jiten.moe/vocabulary/{}/{}", word.jmdict_id?, word.reading_index.unwrap_or_default()))
}

const MINIMUM_GAP: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JitenError {
    NoKey,
    Auth,
    Offline,
    RateLimited,
    Api(String),
}

impl std::fmt::Display for JitenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JitenError::NoKey => write!(f, "No jiten.moe API key is set"),
            JitenError::Auth => write!(f, "jiten.moe refused the API key"),
            JitenError::Offline => write!(f, "jiten.moe can't be reached"),
            JitenError::RateLimited => write!(f, "jiten.moe asked to slow down"),
            JitenError::Api(message) => write!(f, "jiten.moe: {message}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Vocabulary {
    pub word_id: u32,
    pub reading_index: u32,
    pub spelling: String,
    pub reading: String,
    pub state: Option<CardState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Review {
    Again,
    Hard,
    Good,
    Easy,
}

impl Review {
    fn wire(self) -> u8 {
        match self {
            Review::Again => 1,
            Review::Hard => 2,
            Review::Good => 3,
            Review::Easy => 4,
        }
    }
}

#[derive(Clone)]
pub struct JitenClient {
    key: String,
    transport: Arc<dyn Transport>,
    last: Arc<Mutex<Option<Instant>>>,
}

// A reading as jiten.moe writes it, "猫[ねこ]": the kana between the brackets, or the
// whole text when it's kana only.
fn ruby_reading(text: &str) -> &str {
    let inner = text.rfind('[').zip(text.rfind(']')).filter(|(open, close)| open < close).map(|(open, close)| &text[open + 1..close]);
    inner.filter(|r| !r.is_empty()).unwrap_or(text)
}

// The rubies of a reading such as "吾輩[わが]は猫[いはねこ]である", at chars into the text
// without the brackets: the kanji run before each bracketed reading.
fn ruby(text: &str) -> Vec<crate::text::Ruby> {
    let mut out = Vec::new();
    let mut at = 0u32;
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        at += rest[..open].chars().count() as u32;
        let Some(close) = rest[open..].find(']').map(|c| open + c) else { break };
        let reading = &rest[open + 1..close];
        let len = rest[..open].chars().rev().take_while(|c| !is_kana(*c)).count() as u32;
        if len > 0 && !reading.is_empty() {
            out.push(crate::text::Ruby { start: at - len, len, text: reading.to_owned() });
        }
        rest = &rest[close + 1..];
    }
    out
}

// A word's meanings: the flattening of its meanings chunks.
fn meanings(v: &Value) -> Vec<String> {
    v.get("meaningsChunks")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_array)
                .map(|chunk| chunk.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; "))
                .filter(|m| !m.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{3096}' | '\u{30A1}'..='\u{30FA}' | 'ゝ' | 'ゞ' | 'ー')
}

impl JitenClient {
    pub fn new(key: &str) -> Self {
        Self::with_transport(key, http::transport())
    }

    pub fn with_transport(key: &str, transport: Arc<dyn Transport>) -> Self {
        JitenClient { key: key.trim().to_owned(), transport, last: Arc::new(Mutex::new(None)) }
    }

    fn send(&self, get: bool, path: &str, body: Value) -> Result<Value, JitenError> {
        if self.key.is_empty() {
            return Err(JitenError::NoKey);
        }
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let request = Request {
            url: format!("{BASE}{path}"),
            headers: vec![("Authorization".into(), format!("ApiKey {}", self.key)), ("Content-Type".into(), "application/json".into())],
            body: if get { String::new() } else { body.to_string() },
        };
        let mut retried = false;
        loop {
            if let Some(since) = last.map(|at| at.elapsed())
                && since < MINIMUM_GAP
            {
                std::thread::sleep(MINIMUM_GAP - since);
            }
            let answer = if get { self.transport.get(&request) } else { self.transport.post(&request) };
            *last = Some(Instant::now());
            let answer = answer.map_err(|_| JitenError::Offline)?;
            match answer.status {
                200 => {
                    if answer.body.trim().is_empty() {
                        return Ok(Value::Null);
                    }
                    return serde_json::from_str::<Value>(&answer.body).map_err(|_| JitenError::Api("the answer wasn't JSON".into()));
                }
                // A wrong key or a spent parse budget asks for up to a minute: not worth holding the
                // chapter for, as the device finds its words meanwhile.
                429 if !retried && answer.retry_after.unwrap_or(2) <= 10 => {
                    retried = true;
                    std::thread::sleep(Duration::from_secs(answer.retry_after.unwrap_or(2).max(1)));
                }
                429 => return Err(JitenError::RateLimited),
                status => return Err(api_error(status, &answer.body)),
            }
        }
    }

    fn post(&self, path: &str, body: Value) -> Result<Value, JitenError> {
        self.send(false, path, body)
    }

    fn get(&self, path: &str) -> Result<Value, JitenError> {
        self.send(true, path, Value::Null)
    }

    // Whether jiten.moe takes the key, without spending the parsing budget.
    pub fn check(&self) -> Result<(), JitenError> {
        self.post("reader/ping", json!({})).map(|_| ())
    }

    // Words found in a text, with their dictionary form when jiten.moe knows it. Splits as the
    // text has it; a gap (punctuation, what isn't a word) carries no word id.
    pub fn parse(&self, text: &str) -> Result<Vec<Parsed>, JitenError> {
        let mut found = self.parse_words(&[text.to_owned()])?;
        let words = found.pop().unwrap_or_default();
        Ok(words
            .into_iter()
            .map(|w| Parsed {
                word_id: w.jmdict_id.unwrap_or_default(),
                text: w.spelling,
                reading_index: w.reading_index.unwrap_or_default(),
            })
            .collect())
    }

    // The words of each text as jiten.moe finds them, at char offsets into it, with their
    // readings and meanings: the reader's words when jiten.moe does the parsing. The answer
    // carries the dictionary form, reading, meanings and parts of speech of each, and the
    // user's state for it.
    pub fn parse_words(&self, texts: &[String]) -> Result<Vec<Vec<crate::finder::Word>>, JitenError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let json = self.post("reader/parse", json!({ "text": texts }))?;
        let vocabulary = json.get("vocabulary").and_then(Value::as_array).cloned().unwrap_or_default();
        let per_text = json.get("tokens").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(per_text
            .iter()
            .enumerate()
            .map(|(i, tokens)| {
                let mut words: Vec<crate::finder::Word> = tokens
                    .as_array()
                    .map(|l| l.iter().collect::<Vec<_>>())
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|t| {
                        let len = t.get("length").and_then(Value::as_u64)? as usize;
                        if len == 0 {
                            return None;
                        }
                        let start = t.get("start").and_then(Value::as_u64)? as usize;
                        let word_id = t.get("wordId").and_then(Value::as_u64)? as u32;
                        let reading_index = t.get("readingIndex").and_then(Value::as_u64)? as u32;
                        // The token's text as the text has it, for the split to cover it.
                        let spelling: String = texts[i].chars().skip(start).take(len).collect();
                        let v = vocabulary.iter().find(|v| {
                            v.get("wordId").and_then(Value::as_u64) == Some(word_id as u64)
                                && v.get("readingIndex").and_then(Value::as_u64) == Some(reading_index as u64)
                        });
                        Some(crate::finder::Word {
                            start,
                            len,
                            spelling,
                            reading: v
                                .and_then(|v| v.get("reading"))
                                .and_then(Value::as_str)
                                .map(ruby_reading)
                                .unwrap_or_default()
                                .to_owned(),
                            meanings: v.map(meanings).unwrap_or_default(),
                            pos: v
                                .and_then(|v| v.get("partsOfSpeech"))
                                .and_then(Value::as_array)
                                .map(|l| l.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                                .unwrap_or_default(),
                            jmdict_id: (word_id != 0).then_some(word_id),
                            reading_index: (word_id != 0).then_some(reading_index),
                            ruby: v.and_then(|v| v.get("reading")).and_then(Value::as_str).map(ruby).unwrap_or_default(),
                            name: false,
                        })
                    })
                    .collect();
                words.sort_by_key(|w| w.start);
                words
            })
            .collect())
    }

    // A chapter's words at chapter offsets, its blocks sent a few thousand chars at a time
    // (jiten.moe takes 81000 chars a call; smaller batches keep a retry cheap).
    pub fn chapter_words(&self, chapter: &crate::text::Chapter) -> Result<Vec<crate::finder::Word>, JitenError> {
        const BATCH: usize = 20000;
        let mut all = Vec::new();
        let (mut batch, mut size) = (Vec::new(), 0);
        let mut start = 0;
        for b in &chapter.blocks {
            if let Some(t) = b.as_text().filter(|t| !t.text.trim().is_empty()) {
                let chars = t.text.chars().count();
                if size + chars > BATCH {
                    self.words_of(&std::mem::take(&mut batch), &mut all)?;
                    size = 0;
                }
                batch.push((t.text.clone(), start));
                size += chars;
            }
            start += b.char_len();
        }
        self.words_of(&batch, &mut all)?;
        Ok(all)
    }

    // A block longer than jiten.moe takes goes again in halves.
    fn words_of(&self, texts: &[(String, usize)], all: &mut Vec<crate::finder::Word>) -> Result<(), JitenError> {
        let plain: Vec<String> = texts.iter().map(|(t, _)| t.clone()).collect();
        match self.parse_words(&plain) {
            Ok(found) => {
                for (words, (_, at)) in found.into_iter().zip(texts) {
                    all.extend(words.into_iter().map(|mut w| {
                        w.start += at;
                        w
                    }));
                }
                Ok(())
            }
            Err(JitenError::Api(message)) if message.contains("too long") => {
                let (first, second) = match texts {
                    [(text, at)] if text.chars().count() > 1 => split_text(text, *at),
                    [_] => return Err(JitenError::Api(message)),
                    _ => {
                        let (a, b) = texts.split_at(texts.len() / 2);
                        (a.to_vec(), b.to_vec())
                    }
                };
                self.words_of(&first, all)?;
                self.words_of(&second, all)
            }
            Err(e) => Err(e),
        }
    }

    // Every card of the user, with its state.
    pub fn cards(&self) -> Result<Vec<Vocabulary>, JitenError> {
        let json = self.get("user/vocabulary/cards")?;
        let now = chrono::Utc::now();
        Ok(json
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|c| {
                        let due = c.get("due").and_then(Value::as_str).and_then(utc);
                        Some(Vocabulary {
                            word_id: c.get("wordId").and_then(Value::as_u64)? as u32,
                            reading_index: c.get("readingIndex").and_then(Value::as_u64)? as u32,
                            spelling: c.get("wordText").and_then(Value::as_str).unwrap_or_default().to_owned(),
                            reading: String::new(),
                            state: Some(card_state(c.get("state").and_then(Value::as_u64)?, due.is_some_and(|d| d <= now))),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn review(&self, v: &Vocabulary, review: Review) -> Result<(), JitenError> {
        self.post("srs/review", json!({ "wordId": v.word_id, "readingIndex": v.reading_index, "rating": review.wire() })).map(|_| ())
    }

    pub fn add(&self, v: &Vocabulary) -> Result<(), JitenError> {
        self.post(&format!("user/vocabulary/add/{}/{}", v.word_id, v.reading_index), json!({})).map(|_| ())
    }

    // "neverForget-add" or "blacklist-add".
    pub fn set_state(&self, v: &Vocabulary, state: &str) -> Result<(), JitenError> {
        self.post("srs/set-vocabulary-state", json!({ "wordId": v.word_id, "readingIndex": v.reading_index, "state": state })).map(|_| ())
    }

    pub fn state_of(&self, v: &Vocabulary) -> Result<Option<CardState>, JitenError> {
        let json = self.get(&format!("vocabulary/{}/{}/known-state", v.word_id, v.reading_index))?;
        Ok(json.as_array().and_then(|l| l.first()).and_then(Value::as_u64).map(known_state))
    }

    // The known state of each word, in the order of `words` (each a [word id, reading index]).
    // What jiten.moe's own reader asks to colour its words.
    pub fn lookup_states(&self, words: &[(u32, u32)]) -> Result<Vec<Option<CardState>>, JitenError> {
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let list: Vec<Value> = words.iter().map(|(id, index)| json!([id, index])).collect();
        let json = self.post("reader/lookup-vocabulary", json!({ "words": list }))?;
        let states = json.get("result").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(states.iter().map(state_value).collect())
    }

    // Looks a word up in the dictionary: its ids for the other calls.
    pub fn search(&self, query: &str) -> Result<Vec<Vocabulary>, JitenError> {
        let json = self.get(&format!("vocabulary/search?query={}&limit=10", crate::http::query(query)))?;
        Ok(json
            .get("results")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(|r| {
                        Some(Vocabulary {
                            word_id: r.get("wordId").and_then(Value::as_u64)? as u32,
                            reading_index: r.get("readingIndex").and_then(Value::as_u64)? as u32,
                            spelling: r.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                            reading: r.get("rubyText").and_then(Value::as_str).map(ruby_reading).unwrap_or_default().to_owned(),
                            state: None,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }
}

// A word of a parsed text: the split as the text has it, and its id when it's a word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub word_id: u32,
    pub text: String,
    pub reading_index: u32,
}

// jiten.moe's KnownState: 0 New (no card: a new card is Due), 1 Young, 2 Mature, 3 Blacklisted,
// 4 Due, 5 Mastered (its "never forget"), 6 Redundant, 7 Suspended.
pub(crate) fn known_state(v: u64) -> CardState {
    match v {
        0 => CardState::NotInDeck,
        1 => CardState::Learning,
        2 => CardState::Known,
        3 => CardState::Blacklisted,
        4 => CardState::Due,
        5 => CardState::NeverForget,
        6 => CardState::Redundant,
        7 => CardState::Suspended,
        _ => CardState::Unknown,
    }
}

// A card's FsrsState: 0 New, 1 Learning, 2 Review, 3 Relearning, 4 Blacklisted, 5 Mastered,
// 6 Suspended. Young and Mature aren't told apart here (that takes the card's stability): a
// card in review is Known until its chapter's states are asked for.
pub(crate) fn card_state(v: u64, due: bool) -> CardState {
    match v {
        0 => CardState::Due,
        1..=3 if due => CardState::Due,
        1 | 3 => CardState::Learning,
        2 => CardState::Known,
        4 => CardState::Blacklisted,
        5 => CardState::NeverForget,
        6 => CardState::Suspended,
        _ => CardState::Unknown,
    }
}

// jiten.moe writes its times in UTC, with or without the Z.
fn utc(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|t| t.to_utc())
        .ok()
        .or_else(|| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok().map(|t| t.and_utc()))
}

// A word's states, one or several (Due and Young, say): the one to show. Suspended wins, as on
// jiten.moe.
fn state_value(v: &Value) -> Option<CardState> {
    let states: Vec<CardState> = v.as_array()?.iter().filter_map(Value::as_u64).map(known_state).collect();
    if states.contains(&CardState::Suspended) {
        return Some(CardState::Suspended);
    }
    (!states.is_empty()).then(|| CardState::primary_of(&states))
}

fn api_error(status: u16, body: &str) -> JitenError {
    if matches!(status, 401 | 403) {
        return JitenError::Auth;
    }
    // Problem details, or a bare string such as "Text is too long".
    let json: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let message = json
        .as_str()
        .or_else(|| json.get("title").or(json.get("detail")).or(json.get("message")).and_then(Value::as_str))
        .filter(|m| !m.is_empty())
        .unwrap_or("the request failed");
    JitenError::Api(message.to_owned())
}

type Located = Vec<(String, usize)>;

// Two parts at the sentence end nearest the middle, so no word is cut when there is one.
fn split_text(text: &str, at: usize) -> (Located, Located) {
    let chars: Vec<char> = text.chars().collect();
    let middle = chars.len() / 2;
    let cut = (1..chars.len())
        .filter(|&i| matches!(chars[i - 1], '。' | '！' | '？' | '!' | '?' | '\n'))
        .min_by_key(|&i| i.abs_diff(middle))
        .unwrap_or(middle);
    let part = |c: &[char]| c.iter().collect::<String>();
    (vec![(part(&chars[..cut]), at)], vec![(part(&chars[cut..]), at + cut)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Mock, Response};

    #[test]
    fn parsed_words_sit_at_char_offsets_with_their_forms() {
        // 吾輩は猫である (Natsume Soseki, Aozora Bunko), as jiten.moe's reader answers it.
        let mock = Mock::new(|r| {
            assert!(r.url.ends_with("reader/parse"));
            let body: Value = serde_json::from_str(&r.body).unwrap();
            assert_eq!(body["text"], json!(["吾輩は猫である。"]));
            Ok(Response::ok(
                json!({
                    "tokens": [
                        [
                            { "wordId": 100, "readingIndex": 0, "start": 0, "end": 2, "length": 2, "conjugations": [] },
                            { "wordId": 200, "readingIndex": 0, "start": 2, "end": 3, "length": 1, "conjugations": [] },
                            { "wordId": 300, "readingIndex": 0, "start": 3, "end": 4, "length": 1, "conjugations": [] },
                            { "wordId": 400, "readingIndex": 0, "start": 4, "end": 7, "length": 3, "conjugations": [] },
                            { "wordId": 0, "readingIndex": 0, "start": 7, "end": 8, "length": 1, "conjugations": [] },
                        ],
                    ],
                    "vocabulary": [
                        { "wordId": 100, "readingIndex": 0, "spelling": "吾輩", "reading": "吾輩[わがはい]", "partsOfSpeech": ["pronoun"], "meaningsChunks": [["I"], ["we"]], "knownState": [2] },
                        { "wordId": 300, "readingIndex": 0, "spelling": "猫", "reading": "猫[ねこ]", "partsOfSpeech": ["noun"], "meaningsChunks": [["cat"]] },
                    ],
                })
                .to_string(),
            ))
        });
        let client = JitenClient::with_transport("key", mock.clone());
        let words = client.parse_words(&["吾輩は猫である。".into()]).unwrap();
        let found: Vec<(usize, usize, &str, Option<u32>)> =
            words[0].iter().map(|w| (w.start, w.len, w.spelling.as_str(), w.jmdict_id)).collect();
        assert_eq!(
            found,
            [(0, 2, "吾輩", Some(100)), (2, 1, "は", Some(200)), (3, 1, "猫", Some(300)), (4, 3, "である", Some(400)), (7, 1, "。", None)]
        );
        let first = &words[0][0];
        assert_eq!(first.reading, "わがはい");
        assert_eq!(first.meanings, ["I", "we"]);
        assert_eq!(first.pos, ["pronoun"]);
        assert_eq!(first.reading_index, Some(0));
        assert_eq!(first.ruby.len(), 1);
        assert_eq!(words[0][2].reading, "ねこ");
        assert!(mock.requests().iter().all(|r| r.headers.contains(&("Authorization".into(), "ApiKey key".into()))));
    }

    #[test]
    fn an_empty_answer_has_no_words() {
        let mock = Mock::new(|_| Ok(Response::ok(json!({ "tokens": [[]], "vocabulary": [] }).to_string())));
        let client = JitenClient::with_transport("key", mock);
        assert!(client.parse_words(&["吾輩".into()]).unwrap()[0].is_empty());
    }

    #[test]
    fn a_401_is_an_auth_error_and_a_400_carries_its_message() {
        let mock = Mock::new(|r| {
            if r.url.contains("known-state") {
                Ok(Response { status: 401, body: "{}".into(), retry_after: None })
            } else {
                Ok(Response { status: 400, body: json!({ "title": "The text field is required." }).to_string(), retry_after: None })
            }
        });
        let client = JitenClient::with_transport("key", mock);
        let v = Vocabulary { word_id: 1, reading_index: 0, spelling: String::new(), reading: String::new(), state: None };
        assert_eq!(client.state_of(&v), Err(JitenError::Auth));
        assert_eq!(client.parse(""), Err(JitenError::Api("The text field is required.".into())));
    }

    #[test]
    fn a_long_wait_is_not_waited_for() {
        let mock = Mock::new(|_| Ok(Response { status: 429, body: String::new(), retry_after: Some(60) }));
        let client = JitenClient::with_transport("key", mock.clone());
        assert_eq!(client.check(), Err(JitenError::RateLimited));
        assert_eq!(mock.requests().len(), 1);
    }

    #[test]
    fn no_key_no_call() {
        let mock = Mock::new(|_| Ok(Response::ok("[]")));
        let client = JitenClient::with_transport(" ", mock.clone());
        assert_eq!(client.parse("吾輩"), Err(JitenError::NoKey));
        assert!(mock.requests().is_empty());
    }

    #[test]
    fn ruby_readings_come_out_of_the_brackets() {
        assert_eq!(ruby_reading("猫[ねこ]"), "ねこ");
        assert_eq!(ruby_reading("ねこ"), "ねこ");
        assert_eq!(ruby_reading("吾輩[わが]"), "わが");
        let marks: Vec<(u32, u32, String)> = ruby("吾輩[わが]は猫[いはねこ]である").into_iter().map(|r| (r.start, r.len, r.text)).collect();
        assert_eq!(marks, [(0, 2, "わが".to_owned()), (3, 1, "いはねこ".to_owned())]);
    }

    #[test]
    fn looked_up_states_follow_the_words_order() {
        let mock = Mock::new(|r| {
            let body: Value = serde_json::from_str(&r.body).unwrap();
            assert_eq!(body["words"], json!([[100, 0], [300, 1], [400, 0], [500, 0]]));
            Ok(Response::ok(json!({ "result": [[1], [4, 2], [0], [1, 7]] }).to_string()))
        });
        let client = JitenClient::with_transport("key", mock);
        let states = client.lookup_states(&[(100, 0), (300, 1), (400, 0), (500, 0)]).unwrap();
        assert_eq!(states, [Some(CardState::Learning), Some(CardState::Due), Some(CardState::NotInDeck), Some(CardState::Suspended)]);
        assert!(client.lookup_states(&[]).unwrap().is_empty());
    }

    #[test]
    fn cards_carry_their_state_and_due_ones_are_due() {
        let mock = Mock::new(|_| {
            Ok(Response::ok(
                json!([
                    { "wordId": 100, "readingIndex": 0, "wordText": "猫", "state": 2, "due": "2999-01-01T00:00:00Z" },
                    { "wordId": 200, "readingIndex": 1, "wordText": "犬", "state": 2, "due": "2000-01-01T00:00:00" },
                    { "wordId": 300, "readingIndex": 0, "wordText": "鳥", "state": 5, "due": "2000-01-01T00:00:00Z" },
                ])
                .to_string(),
            ))
        });
        let cards = JitenClient::with_transport("key", mock).cards().unwrap();
        let states: Vec<(u32, &str, Option<CardState>)> = cards.iter().map(|c| (c.word_id, c.spelling.as_str(), c.state)).collect();
        assert_eq!(
            states,
            [(100, "猫", Some(CardState::Known)), (200, "犬", Some(CardState::Due)), (300, "鳥", Some(CardState::NeverForget))]
        );
    }

    #[test]
    fn a_text_too_long_goes_again_in_halves() {
        // 吾輩は猫である。名前はまだ無い。 (Natsume Soseki, Aozora Bunko)
        let mock = Mock::new(|r| {
            let body: Value = serde_json::from_str(&r.body).unwrap();
            let texts: Vec<&str> = body["text"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
            if texts.concat().chars().count() > 8 {
                return Ok(Response { status: 400, body: json!("Text is too long").to_string(), retry_after: None });
            }
            let tokens: Vec<Value> = texts.iter().map(|_| json!([{ "wordId": 1, "readingIndex": 0, "start": 0, "length": 1 }])).collect();
            Ok(Response::ok(json!({ "tokens": tokens, "vocabulary": [] }).to_string()))
        });
        let client = JitenClient::with_transport("key", mock);
        let mut all = Vec::new();
        client.words_of(&[("吾輩は猫である。名前はまだ無い。".to_owned(), 10)], &mut all).unwrap();
        assert_eq!(all.iter().map(|w| w.start).collect::<Vec<_>>(), [10, 18]);
    }
}

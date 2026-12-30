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
    Some(format!("https://jiten.moe/vocabulary/{}/0", word.jmdict_id?))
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

    // Words found in a text, with their ids, as the text has them. A gap (punctuation, what isn't a
    // word) has no word id.
    pub fn parse(&self, text: &str) -> Result<Vec<Parsed>, JitenError> {
        let json = self.post("reader/parse", json!({ "text": [text] }))?;
        let number = |t: &Value, key: &str| t.get(key).and_then(Value::as_u64);
        let tokens = json.pointer("/tokens/0").and_then(Value::as_array);
        Ok(tokens
            .into_iter()
            .flatten()
            .filter_map(|t| {
                Some(Parsed {
                    word_id: number(t, "wordId")? as u32,
                    text: text.chars().skip(number(t, "start")? as usize).take(number(t, "length")? as usize).collect(),
                    reading_index: number(t, "readingIndex")? as u32,
                })
            })
            .collect())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Mock, Response};

    #[test]
    fn parsed_words_have_their_ids_and_the_texts_own_spelling() {
        // 吾輩は猫である (Natsume Soseki, Aozora Bunko), in the shape jiten.moe's reader answers.
        let mock = Mock::new(|_| {
            let token =
                |id: u32, index: u32, start: u32, len: u32| json!({ "wordId": id, "readingIndex": index, "start": start, "length": len });
            Ok(Response::ok(json!({ "tokens": [[token(100, 0, 0, 2), token(300, 1, 3, 1), token(0, 0, 7, 1)]] }).to_string()))
        });
        let found = JitenClient::with_transport("key", mock).parse("吾輩は猫である。").unwrap();
        let found: Vec<(u32, &str, u32)> = found.iter().map(|p| (p.word_id, p.text.as_str(), p.reading_index)).collect();
        assert_eq!(found, [(100, "吾輩", 0), (300, "猫", 1), (0, "。", 0)]);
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
}

// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

pub mod jmdict;

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::library::fsutil::{read_json, write_json};
use crate::platform::Platform;

pub const JMDICT_ASSET: &str = "jmdict.sqlite.xz";
pub const WORDS_ASSET: &str = "words.pack.xz";
pub const VERSION_ASSET: &str = "version.json";

pub const FORMAT: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictVersion {
    pub format: u32,
    pub jmdict: String,
    #[serde(default)]
    pub jmdict_date: String,
    // The word finder's dictionary; empty where an older version of the app unpacked the rest.
    #[serde(default)]
    pub words: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DictState {
    Missing,
    Unpacking(&'static str),
    Ready(DictVersion),
    Failed(String),
}

#[derive(Clone)]
pub struct DictStore {
    dir: PathBuf,
    state: Arc<Mutex<DictState>>,
}

impl DictStore {
    pub fn new(data_dir: &Path) -> Self {
        let dir = data_dir.join("dict");
        let state = match read_json::<DictVersion>(&dir.join(VERSION_ASSET)) {
            Some(v) if v.format == FORMAT && dir.join("jmdict.sqlite").is_file() => DictState::Ready(v),
            _ => DictState::Missing,
        };
        DictStore { dir, state: Arc::new(Mutex::new(state)) }
    }

    pub fn state(&self) -> DictState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, s: DictState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    pub fn jmdict_path(&self) -> PathBuf {
        self.dir.join("jmdict.sqlite")
    }

    pub fn words_path(&self) -> PathBuf {
        self.dir.join("words.pack")
    }

    pub fn installed(&self) -> Option<DictVersion> {
        match self.state() {
            DictState::Ready(v) => Some(v),
            _ => None,
        }
    }

    pub fn prepare(&self, platform: &dyn Platform) {
        let bundled = platform.bundled(VERSION_ASSET).and_then(|mut r| {
            let mut s = String::new();
            r.read_to_string(&mut s).ok()?;
            serde_json::from_str::<DictVersion>(&s).ok()
        });
        let Some(bundled) = bundled else {
            if self.installed().is_none() {
                self.set(DictState::Failed("This build has no dictionaries: run cargo xtask dict.".into()));
            }
            return;
        };
        let have = self.installed().unwrap_or_default();
        let old = Stale {
            // The pack's form belongs to the app's version, so any difference counts.
            words: !bundled.words.is_empty() && (have.words != bundled.words || !self.words_path().is_file()),
            jmdict: newer(&bundled.jmdict, &have.jmdict),
        };
        if !old.words && !old.jmdict {
            return;
        }
        // An older app over a newer JMdict keeps it.
        let version = if old.jmdict { bundled } else { DictVersion { words: bundled.words, ..have } };
        if let Err(e) = self.unpack(platform, &version, old) {
            log::warn!("unpacking the dictionaries: {e}");
            self.set(DictState::Failed(e.to_string()));
        }
    }

    fn unpack(&self, platform: &dyn Platform, version: &DictVersion, old: Stale) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        self.set(DictState::Unpacking("Preparing the word finder"));
        if old.words {
            self.unpack_file(platform, WORDS_ASSET, &self.words_path())?;
        }
        if old.jmdict {
            self.set(DictState::Unpacking("Preparing the dictionary"));
            self.unpack_file(platform, JMDICT_ASSET, &self.jmdict_path())?;
        }
        // The dictionary of the finder that versions up to 0.8.1 had, 48 MB.
        let _ = std::fs::remove_dir_all(self.dir.join("ipadic"));
        write_json(&self.dir.join(VERSION_ASSET), version)?;
        self.set(DictState::Ready(version.clone()));
        Ok(())
    }

    fn unpack_file(&self, platform: &dyn Platform, asset: &str, to: &Path) -> std::io::Result<()> {
        let source = platform.bundled(asset).ok_or_else(|| std::io::Error::other("a dictionary is missing from the app"))?;
        let tmp = to.with_added_extension("tmp");
        let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        xz(source, &mut out)?;
        out.into_inner().map_err(|e| e.into_error())?;
        std::fs::rename(&tmp, to)
    }
}

// Which of the dictionaries aren't the app's yet.
#[derive(Clone, Copy)]
struct Stale {
    words: bool,
    jmdict: bool,
}

pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split(['.', '+', '-']).map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) > parts(b)
}

fn xz(source: Box<dyn Read + Send>, out: &mut impl std::io::Write) -> std::io::Result<()> {
    lzma_rs::xz_decompress(&mut BufReader::with_capacity(1 << 16, source), out).map_err(|e| std::io::Error::other(format!("{e:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::PlatformEvent;
    use crate::testing::tempdir;

    // An app that has only the word finder's dictionary to give, so asking for another fails.
    struct App {
        version: DictVersion,
    }

    impl Platform for App {
        fn data_dir(&self) -> PathBuf {
            PathBuf::new()
        }
        fn bundled(&self, name: &str) -> Option<Box<dyn Read + Send>> {
            let mut packed = Vec::new();
            match name {
                VERSION_ASSET => packed = serde_json::to_vec(&self.version).unwrap(),
                WORDS_ASSET => lzma_rs::xz_compress(&mut &b"pack"[..], &mut packed).unwrap(),
                _ => return None,
            }
            Some(Box::new(std::io::Cursor::new(packed)))
        }
        fn accent_color(&self) -> Option<u32> {
            None
        }
        fn pick_epub(&self) {}
        fn poll_events(&self) -> Vec<PlatformEvent> {
            Vec::new()
        }
        fn open_url(&self, _: &str) -> bool {
            false
        }
    }

    #[test]
    fn an_app_with_the_old_finder_gets_the_new_dictionary_and_keeps_jmdict() {
        let data = tempdir("dict-update");
        let dir = data.join("dict");
        std::fs::create_dir_all(dir.join("ipadic")).unwrap();
        std::fs::write(dir.join("jmdict.sqlite"), "jmdict").unwrap();
        std::fs::write(dir.join(VERSION_ASSET), r#"{"format": 1, "jmdict": "3.6.2+20261201004531", "ipadic": "2.7.0"}"#).unwrap();

        let store = DictStore::new(&data);
        // Its own JMdict is older than the one unpacked, which stays.
        let version = DictVersion { format: FORMAT, jmdict: "3.6.2+20261019180022".into(), words: "a".into(), ..DictVersion::default() };
        store.prepare(&App { version: version.clone() });
        let have = DictStore::new(&data).installed().expect("ready after a restart too");
        assert_eq!((have.jmdict.as_str(), have.words.as_str()), ("3.6.2+20261201004531", "a"));
        assert_eq!(store.state(), DictState::Ready(have));
        assert_eq!(std::fs::read(store.words_path()).unwrap(), b"pack");
        assert!(!dir.join("ipadic").exists());
        assert_eq!(std::fs::read(store.jmdict_path()).unwrap(), b"jmdict");
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("3.6.10+20270101000000", "3.6.9+20261012204142"));
        assert!(!newer("3.6.2+20261019180022", "3.6.2+20261019180022"));
        assert!(!newer("3.6.2", "3.7.0"));
    }
}

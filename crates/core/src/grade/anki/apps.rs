// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

// The Anki apps on Android that Rubiyomi can use: AnkiDroid, and builds of it with an id of their
// own that let other apps in as it does. One more is a line here, and its package and permission
// in AndroidManifest.xml, as Android only gives an app the permissions its manifest names.

#[derive(Debug, PartialEq, Eq)]
pub struct AnkiApp {
    pub package: &'static str,
    pub name: &'static str,
}

pub const ANKIDROID: &AnkiApp = &APPS[0];

pub const APPS: &[AnkiApp] = &[
    AnkiApp { package: "com.ichi2.anki", name: "AnkiDroid" },
    AnkiApp { package: "com.ichi2.anki.a", name: "AnkiDroid.A" },
    AnkiApp { package: "com.ichi2.anki.b", name: "AnkiDroid.B" },
    AnkiApp { package: "io.github.pedrubik2000.kuma3", name: "kuma3" },
];

impl AnkiApp {
    // As the settings keep it. AnkiDroid is empty, as in the settings from before there was a choice.
    pub fn saved(&self) -> &'static str {
        if self == ANKIDROID { "" } else { self.package }
    }

    pub fn from_saved(saved: &str) -> Option<&'static AnkiApp> {
        APPS.iter().find(|a| a.saved() == saved)
    }
}

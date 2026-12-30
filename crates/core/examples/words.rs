// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

// `words DATA TEXT`: the words the finder sees in a text; with a file for TEXT, a paragraph
// a line, only their number, the time they took and the memory in use. DATA is the data folder of
// an app that has unpacked its dictionaries.

use std::time::Instant;

use rubiyomi_core::dict::DictStore;
use rubiyomi_core::finder::Finder;

fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = |name: &str| status.lines().find(|l| l.starts_with(name)).map(|l| l.split_whitespace().skip(1).collect::<String>());
    format!("{} resident, {} at most", line("VmRSS").unwrap_or_default(), line("VmHWM").unwrap_or_default())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, text] = args.as_slice() else { return Err("usage: words DATA TEXT".into()) };
    println!("before: {}", memory());
    let start = Instant::now();
    let finder = Finder::open(&DictStore::new(data.as_ref()))?;
    println!("opened in {:.0?}: {}", start.elapsed(), memory());
    let Ok(file) = std::fs::read_to_string(text) else {
        for w in finder.words(text).iter().filter_map(|w| finder.word_at(text, w.start)) {
            println!("{w:?}");
        }
        return Ok(());
    };
    for round in ["first", "again"] {
        let start = Instant::now();
        let words: Vec<_> = file.lines().flat_map(|l| finder.words(l)).collect();
        let grammar = words.iter().filter(|w| w.grammar).count();
        println!(
            "{round}: {} chars, {} words, {grammar} of them grammar, {:.0?}: {}",
            file.chars().count(),
            words.len(),
            start.elapsed(),
            memory()
        );
    }
    Ok(())
}

// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Alessandro La Conca

use std::path::Path;
use std::process::Command;

use word_parser_tools::download::{Download, fetch};

// Bump to the newest jmdict-simplified English release before each Rubiyomi release.
const JMDICT_VERSION: &str = "3.6.2+20261228215504";
const JMDICT_URL: &str =
    "https://github.com/scriptin/jmdict-simplified/releases/download/3.6.2%2B20261228215504/jmdict-eng-3.6.2%2B20261228215504.json.tgz";
const JMDICT_SHA256: &str = "d2f07cd5df3115ebdf93475378f1495e55eb514bee869c2ffabb14315eb2301b";

const DATA_LICENCE: &str = "\
jmdict.sqlite is an index built by Rubiyomi's `cargo xtask dict` from JMdict (English),
through the jmdict-simplified release named in version.json. No copyright is claimed
over the data.

JMdict is the property of the Electronic Dictionary Research and Development Group
(https://www.edrdg.org/), and is used in conformance with the Group's licence
(https://www.edrdg.org/edrdg/licence.html). Project page:
https://www.edrdg.org/wiki/index.php/JMdict-EDICT_Dictionary_Project

The data, and this index derived from it, are licensed under the Creative Commons
Attribution-ShareAlike 4.0 International licence (CC BY-SA 4.0):
https://creativecommons.org/licenses/by-sa/4.0/

words.pack is the dictionary of the word finder: JMdict, from the Group's own file,
under the same licence CC BY-SA 4.0, with the small lexicon and connection costs of
SudachiDict (Apache-2.0, with parts of UniDic under a BSD licence), counts of words in
the Tanaka corpus (CC BY 2.0 FR) and the deconjugation rules of JL (Apache-2.0). Their
notices are in THIRD_PARTY_NOTICES.md.
";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("dict") => dict(),
        _ => {
            eprintln!("usage: cargo xtask dict");
            std::process::exit(2);
        }
    }
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status()?;
    if !status.success() {
        return Err(format!("{cmd:?} failed").into());
    }
    Ok(())
}

fn dict() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or("no workspace root")?.to_path_buf();
    let build = root.join("dist/build");
    let out = root.join("dist/dict");
    std::fs::create_dir_all(&build)?;
    std::fs::create_dir_all(&out)?;

    let date = jmdict(&build)?;
    eprintln!("building the word finder's dictionary");
    let words = word_parser_tools::make(&build.join("words"), &build.join("words.pack"))?.to_string();
    for (from, to) in [("jmdict.sqlite", "jmdict.sqlite.xz"), ("words.pack", "words.pack.xz")] {
        eprintln!("compressing {from}");
        run(Command::new("xz").args(["-9e", "-T0", "-k", "-f", "-c"]).arg(build.join(from)).stdout(std::fs::File::create(out.join(to))?))?;
    }
    let version = serde_json::json!({
        "format": rubiyomi_core::dict::FORMAT,
        "jmdict": JMDICT_VERSION,
        "jmdict_date": date,
        "jmdict_licence": rubiyomi_core::dict::jmdict::LICENCE,
        "words": words,
    });
    std::fs::write(out.join("version.json"), serde_json::to_string_pretty(&version)?)?;
    std::fs::write(out.join("DATA-LICENCE.txt"), DATA_LICENCE)?;
    for f in ["jmdict.sqlite.xz", "words.pack.xz", "version.json", "DATA-LICENCE.txt"] {
        eprintln!("{:>12} bytes  dist/dict/{f}", std::fs::metadata(out.join(f))?.len());
    }
    Ok(())
}

fn jmdict(build: &Path) -> Result<String> {
    let tgz = fetch(build, &Download { file: "jmdict-eng.json.tgz", url: JMDICT_URL, sha256: Some(JMDICT_SHA256) })?;
    let unpacked = build.join("jmdict-eng");
    let _ = std::fs::remove_dir_all(&unpacked);
    std::fs::create_dir_all(&unpacked)?;
    run(Command::new("tar").arg("-xzf").arg(&tgz).arg("-C").arg(&unpacked))?;
    let json = std::fs::read_dir(&unpacked)?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .ok_or("the JMdict archive holds no JSON")?;
    eprintln!("building the JMdict index");
    let info = rubiyomi_core::dict::jmdict::build(std::fs::File::open(&json)?, &build.join("jmdict.sqlite"), |n| {
        if n % 50_000 == 0 {
            eprintln!("  {n} words");
        }
    })?;
    eprintln!("  {} words, JMdict of {}", info.words, info.date);
    Ok(info.date)
}

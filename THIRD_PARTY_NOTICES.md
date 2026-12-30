# Third-party notices

Rubiyomi is under the MIT licence. It is built from, and ships with, the
components below. Fonts and artwork that ship inside the app, which carry
their own notices, come first.

## Zen Old Mincho (launcher icon)

The ルビ letters in the launcher icon are outlines of *Zen Old Mincho Bold*,
Copyright 2021 The Zen Old Mincho Project Authors
(<https://github.com/googlefonts/zen-oldmincho>), licensed under the SIL Open
Font License, Version 1.1: <https://openfontlicense.org>. The font itself is
not shipped; only the outlines of two glyphs, as part of the icon.

## JMdict (dictionary data, bundled)

This app uses the [JMdict/EDICT](https://www.edrdg.org/wiki/index.php/JMdict-EDICT_Dictionary_Project)
dictionary files. These files are the property of the
[Electronic Dictionary Research and Development Group](https://www.edrdg.org/),
and are used in conformance with the Group's
[licence](https://www.edrdg.org/edrdg/licence.html).

Only the English JMdict is used, as released by
[jmdict-simplified](https://github.com/scriptin/jmdict-simplified). The data,
and the index `cargo xtask dict` builds from it (`jmdict.sqlite`), are
licensed under the
[Creative Commons Attribution-ShareAlike 4.0](https://creativecommons.org/licenses/by-sa/4.0/)
licence; no copyright is claimed over them. The release used is pinned, with
its checksum, in `xtask/src/main.rs` and moved to the newest one before each
Rubiyomi release; the data is fetched at build time and never committed. In
the app: Settings → About → Dictionary.

## The word finder's dictionary (bundled)

`words.pack`, built by `cargo xtask dict` and never committed, holds JMdict
(from the EDRDG's own `JMdict_e` file of the day it is built, CC BY-SA 4.0, as
above), and what the notices below name. They are also shown in the app under
Settings → About → Word finder. The rules, with their
licence, and how it all fits are in the parser's repository,
https://github.com/Calonca/rubiyomi-core (`crates/word-parser/rules`,
`docs/word-parser.md`).

```
==============================================================================
SudachiDict (words, readings and connection costs of the word finder)
==============================================================================

https://github.com/WorksApplications/SudachiDict, small, version 20261015, by Works
Applications Co., Ltd.
Apache License, Version 2.0

Changes: words.pack holds its small lexicon and connection costs in a
form of our own. Classical inflections were left out, near-equal rows and columns of the
costs were merged and the costs rounded. The rules for unknown words in
the word finder use ids and costs of unk.def of sudachi.rs
(https://github.com/WorksApplications/sudachi.rs, Apache License, Version 2.0).

Its own notice:

LEGAL NOTICE INFORMATION
========================

- All the files in this distribution are covered under the Apache License
version 2.0. (see the file LICENSE-2.0.txt)


- src/main/text/small_lex.csv contains a part
  of UniDic (https://unidic.ninjal.ac.jp/).
- src/main/text/matrix.def.zip is a part of UniDic.

Copyright (c) 2011-2013, The UniDic Consortium
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

 * Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.

 * Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the
   distribution.

 * Neither the name of the UniDic Consortium nor the names of its
   contributors may be used to endorse or promote products derived
   from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

==============================================================================
JL and Nazeka (rules that take inflected words back to their dictionary form)
==============================================================================

https://github.com/rampaa/JL, commit 66c3431fe0241b759c2e2e42395450995a5efb7a
Based on the rules of Nazeka, https://github.com/wareya/nazeka, Copyright 2017-2019 wareya
Apache License, Version 2.0, both

Changes: the rules are JL's, unchanged; they are written into words.pack in another form.
The code that applies them was written for this project.

==============================================================================
Tanaka corpus (how often words are used)
==============================================================================

https://www.edrdg.org/wiki/index.php/Tanaka_Corpus, kept by the Tatoeba project
Creative Commons Attribution 2.0 France, https://creativecommons.org/licenses/by/2.0/fr/

Changes: only counts of its words are in words.pack, none of its sentences.
```

## Material Symbols (icons)

The icon font, *Material Symbols Rounded*, by Google, as the
`egui_material_icons` crate (MIT) packs it. Licensed under the Apache License,
Version 2.0: <https://www.apache.org/licenses/LICENSE-2.0>.
The app ships a subset of it, cut down to the icons it uses
(`crates/app/assets/MaterialSymbolsRounded-subset.ttf`, made by
`tool/icon-font.py`); the glyphs are unchanged.
Source: <https://github.com/google/material-design-icons>. Credited in the
app under Settings → About.

## NSH (native-shell)

The app draws its screens with NSH, <https://github.com/longbridge/native-shell>,
licensed under the Apache License, Version 2.0:
<https://www.apache.org/licenses/LICENSE-2.0>. On Android it also ships NSH's
Java runtime classes, under the same licence. Settings → About credits it.
Among them is NSH's Java port of rustls-platform-verifier's Android component,
copyright the rustls-platform-verifier authors (MIT OR Apache-2.0,
<https://github.com/rustls/rustls-platform-verifier>).

## Material Color Utilities

The colour-scheme maths (HCT, tonal palettes, dynamic colour) is Google's
Material Color Utilities (Apache-2.0,
<https://github.com/material-foundation/material-color-utilities>), through
its Rust port `material-colors` (MIT OR Apache-2.0,
<https://github.com/Aiving/material-colors>).

## Root certificates (jpdb.io and GitHub connections)

HTTPS to jpdb.io, and to GitHub for the update check, is checked against Mozilla's list of root certificates,
bundled through the `webpki-roots` crate (CDLA-Permissive-2.0,
<https://github.com/rustls/webpki-roots>; the list itself comes from
Mozilla's CA Certificate Program through the Common CA Database,
<https://www.ccadb.org/>).

## AppImage runtime (Linux download)

The Linux AppImage starts through the AppImage type 2 runtime
(<https://github.com/AppImage/type2-runtime>, MIT), added by appimagetool. It
is statically linked with libfuse 3 (LGPL-2.1-or-later,
<https://github.com/libfuse/libfuse>), squashfuse (BSD-2-Clause,
<https://github.com/vasi/squashfuse>), zstd (BSD-3-Clause,
<https://github.com/facebook/zstd>) and zlib (Zlib). The runtime's source,
and the means to relink it, are at those addresses; the app itself can be
taken out of the AppImage with `--appimage-extract`.

## Rust crates

Every crate in `Cargo.lock` is under a licence on the allow-list in
`deny.toml`, checked by `cargo deny check licenses` in CI.

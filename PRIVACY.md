# Rubiyomi privacy policy

Last updated: 12 December 2026.

Rubiyomi collects no data. It has no account, no analytics, no ads and no
crash reporting, and its author receives nothing from it.

## What stays on your device

The books you add, your reading position, the words you looked up, your
reading stats and your settings are stored in the app's private storage on
your device. Uninstalling the app deletes them. If you have Android's backup
turned on, it may include them in your own Google backup; your keys are kept
out of it.

Your jpdb.io and jiten.moe API keys, AnkiConnect key and WaniKani token are stored encrypted, with a key
held in the Android Keystore (on Linux, in the desktop's secret service; on
Windows, in the Credential Manager). Without a secret service on Linux a key
is not kept at all, and you are asked for it again.

## The update check

The desktop downloads from GitHub (the Linux AppImage and the Windows .exe)
look for a newer version when they start. This is the one call Rubiyomi makes
on its own:

- **What it does.** It asks GitHub's public API for the latest Rubiyomi
  release (`api.github.com/repos/Calonca/rubiyomi/releases/latest`).
- **What it sends.** Nothing but a normal request: your IP address, as with
  any connection, and `Rubiyomi/<version>` as the user agent. No identifier,
  nothing about your books, words, stats or settings. GitHub's privacy
  statement applies to the request.
- **Updating.** Only when you choose Update does the app download the new
  version from GitHub, and check it against its published SHA-256.
- **Turning it off.** Settings → Updates → "Check for updates when Rubiyomi
  starts". The "Check for updates" button there still works when you want it.
- **Not on Android.** The Android app has no update check: the Play Store
  updates it.

## What leaves your device, and only if you choose it

- **jpdb.io.** If you choose jpdb.io for reviews, Rubiyomi sends your API key
  and the words of the chapter you are reading to jpdb.io, to colour them by
  your cards, and the word and its sentence when you grade or add a card.
  jpdb.io's own privacy policy applies to what it receives.
- **jpdb.io parsing.** If you choose jpdb.io under Settings → Parsing,
  Rubiyomi sends your API key and the text of each chapter you open to
  jpdb.io, once per chapter, to find its words.
- **jiten.moe.** If you choose jiten.moe for reviews, Rubiyomi sends your API
  key to jiten.moe to download your cards, which are kept on the device to
  colour words, and the words of the chapter you are reading, to colour them
  by your cards. When you grade, add, blacklist or never-forget a word, it
  sends that word and the review, and the word's sentence when the word must
  be found in it. jiten.moe's own privacy policy applies to what it receives.
- **jiten.moe parsing.** If you choose jiten.moe under Settings → Parsing,
  Rubiyomi sends your API key and the text of each chapter you open to
  jiten.moe, once per chapter, to find its words.
- **Anki.** If you choose Anki, Rubiyomi reads and writes your cards through
  AnkiDroid, or another Anki app you choose from those Rubiyomi knows, on the
  same phone (with the permission you grant), or through AnkiConnect at the address you enter on a computer. Nothing goes to a server
  unless that address is one.
- **WaniKani.** If you choose WaniKani, Rubiyomi sends your API token to
  WaniKani to download its vocabulary and your progress on it, which are kept
  on the device to colour words; nothing from your books is sent. When you
  grade a word, it sends that review (the item and whether you got it right).
  WaniKani's own privacy policy applies to what it receives.
- **Selected text.** If you choose Translate, Share or another app's action for
  text you selected on Android, that text goes to that app, whose own privacy
  policy applies.
- **Links.** "Open on jpdb.io", "Open on jiten.moe", "Open on WaniKani" and other links open in your browser.

The dictionary is bundled with the app, so unless you choose jpdb.io or
jiten.moe for parsing, looking words up never uses the internet.

Settings → Privacy policy opens this page.

## Permissions

- *Internet*: only for jpdb.io, jiten.moe, WaniKani or AnkiConnect, as above.
- *AnkiDroid database*, and the same of AnkiDroid's parallel builds and kuma3:
  only if you choose Anki on the phone, and only the app you choose.

## Contact

Questions: open an issue at https://github.com/Calonca/rubiyomi/issues.

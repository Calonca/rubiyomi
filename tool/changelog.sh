#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Prints the file with the Play Store notes of this build. Fails if tool/android.sh still has the
# version code of an earlier v* tag, or if the notes are missing or too long for the Play Store.
set -euo pipefail
cd "$(dirname "$0")/.."
code_of() { sed -n 's/^version_code=//p'; }
code=$(code_of < tool/android.sh)
for tag in $(git tag -l 'v*'); do
  [ "$(git rev-parse "$tag^{commit}")" != "$(git rev-parse HEAD)" ] || continue
  old=$(git show "$tag:tool/android.sh" 2>/dev/null | code_of || true)
  if [ -n "$old" ] && [ "$old" -ge "$code" ]; then
    echo "version_code $code is not above that of $tag ($old): raise it in tool/android.sh" >&2
    exit 1
  fi
done
notes=fastlane/metadata/android/en-US/changelogs/$code.txt
[ -s "$notes" ] || { echo "$notes is missing" >&2; exit 1; }
[ "$(wc -m < "$notes")" -le 500 ] || { echo "$notes has more than 500 characters" >&2; exit 1; }
echo "$notes"

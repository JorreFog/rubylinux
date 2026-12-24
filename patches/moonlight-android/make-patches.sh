#!/bin/sh
# For maintainers: export the commits on top of the pinned upstream commit as the patch series.
# Usage: make-patches.sh <patched moonlight-android checkout>
set -eu
base=4a73faff34d4e6850c12a9a2dbf23274de2b6876
here=$(cd "$(dirname "$0")" && pwd)
src=${1:?usage: make-patches.sh <patched moonlight-android checkout>}
rm -f "$here"/0*.patch
git -C "$src" format-patch -q --zero-commit --no-signature -o "$here" "$base"
# Tool trailers belong in a repository's history, not in the patches
sed -i -e '/^Co-Authored-By: /d' -e '/^Claude-Session: /d' "$here"/0*.patch
ls "$here"/0*.patch

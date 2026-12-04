#!/bin/sh
# Fetch vial-qmk at one pinned commit into the git-ignored cache used by the
# test-only vile-fw crate. vial-qmk is GPL-2.0-or-later; it is fetched, never
# committed. Submodules are not fetched: the host build needs none of them.
#
# Usage: tools/fetch-vial-qmk.sh [destination]
# Default destination: .cache/vial-qmk/<commit> under the repository root.
set -eu

COMMIT=dd43959ae5c08d8a28d38a1acf7b04e86b14a344
URL=https://github.com/vial-kb/vial-qmk.git

root=$(cd "$(dirname "$0")/.." && pwd)
dest=${1:-"$root/.cache/vial-qmk/$COMMIT"}

if [ -f "$dest/.fetched" ]; then
    echo "vial-qmk $COMMIT already at $dest"
    exit 0
fi

rm -rf "$dest"
mkdir -p "$dest"
git -C "$dest" init -q
git -C "$dest" remote add origin "$URL"
git -C "$dest" fetch -q --depth 1 origin "$COMMIT"
git -C "$dest" checkout -q --detach FETCH_HEAD
test "$(git -C "$dest" rev-parse HEAD)" = "$COMMIT"
touch "$dest/.fetched"
echo "vial-qmk $COMMIT fetched to $dest"

#!/usr/bin/env bash
# Builds BWConvert: bwconvert (command) and bwconvert-gui (window). The cargo packages are still called negconvert and negconvert-gui.
#
# negconvert is built inside a LightCraft workspace (https://github.com/storytold/lightcraft), as two extra apps next to LightCraft's
# own crates: apps/negconvert and apps/negconvert-gui. The folder ./lightcraft in this repository holds the 13 LightCraft crates that
# negconvert needs (an unchanged part of LightCraft's main branch at commit 041c8db, 20 November 2026; its version number says 0.21.1).
# This script puts the sources of this repository in the folders cargo needs, runs the
# tests and builds. Nothing of LightCraft is changed.
#
# Usage:
#   ./build.sh                  use ./lightcraft, then test and build
#   ./build.sh /path/to/lc      use a full LightCraft checkout instead (commit 041c8db is the one negconvert was made with);
#                               when the folder does not exist, LightCraft at that commit is fetched there
#   ./build.sh --no-test        build without running the tests
#   ./build.sh --copy-only      only copy the sources into the checkout (no tests, no build)
# The folder can also be given as LIGHTCRAFT_DIR. The programs end up in <checkout>/target/release/.
# Needs: a Rust toolchain (rustc 1.95 or newer, as LightCraft asks), git, and internet for the first build (cargo fetches the crates).
# The first build takes a quarter of an hour and about 3 GB of disk.
set -euo pipefail

LIGHTCRAFT_COMMIT="041c8db2f7d5fead62d012909ebf06e87b5a289e"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TEST=1; BUILD=1; LC="${LIGHTCRAFT_DIR:-$HERE/lightcraft}"
for arg in "$@"; do
  case "$arg" in
    --no-test) TEST=0 ;;
    --copy-only) TEST=0; BUILD=0 ;;
    -h|--help) sed -n '2,19p' "$0"; exit 0 ;;
    -*) echo "unknown option $arg" >&2; exit 1 ;;
    *) LC="$arg" ;;
  esac
done

if [ ! -d "$LC" ]; then
  echo "getting LightCraft (commit $LIGHTCRAFT_COMMIT) in $LC"
  git init -q "$LC"
  git -C "$LC" fetch -q --depth 1 https://github.com/storytold/lightcraft "$LIGHTCRAFT_COMMIT"
  git -C "$LC" checkout -q FETCH_HEAD
fi
[ -f "$LC/Cargo.toml" ] || { echo "$LC is not a LightCraft workspace (no Cargo.toml)" >&2; exit 1; }

APPS="$LC/apps"
SOURCES="lib.rs digitaal.rs contactvel.rs contactvel-letter.ttf lang.rs flatfield.rs mono.rs scancheck.rs focus.rs framecheck.rs fieldfit.rs icc.rs paper.rs dust.rs dustclass.rs dustmodel.json sky.rs dodge.rs zones.rs lens.rs copy.rs detail.rs effects.rs recovery.rs tiffpar.rs main.rs"
mkdir -p "$APPS/negconvert/src" "$APPS/negconvert/examples" "$APPS/negconvert/testdata" "$APPS/negconvert-gui/src" "$APPS/negconvert-gui/help"
for f in $SOURCES; do cp "$HERE/$f" "$APPS/negconvert/src/$f"; done
cp "$HERE/Cargo.toml" "$APPS/negconvert/Cargo.toml"
cp "$HERE"/examples/*.rs "$APPS/negconvert/examples/"
cp "$HERE"/testdata/* "$APPS/negconvert/testdata/"
cp "$HERE/gui/main.rs" "$APPS/negconvert-gui/src/main.rs"
cp "$HERE/gui/Cargo.toml" "$APPS/negconvert-gui/Cargo.toml"
cp "$HERE/gui/icon-256.rgba" "$APPS/negconvert-gui/icon-256.rgba"
cp -r "$HERE"/help/. "$APPS/negconvert-gui/help/"
echo "sources copied into $APPS"
[ "$BUILD" = 1 ] || exit 0

cd "$LC"
if [ "$TEST" = 1 ]; then cargo test --release -p negconvert -p negconvert-gui; fi
cargo build --release -p negconvert -p negconvert-gui
echo
echo "built: $LC/target/release/bwconvert and $LC/target/release/bwconvert-gui"
echo "install, for example:  cp $LC/target/release/bwconvert $LC/target/release/bwconvert-gui ~/.local/bin/"

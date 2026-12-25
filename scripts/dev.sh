#!/bin/sh
# Open the latest debug build of this checkout, building it only if something changed since the last one.
# Closes the copy this script opened before.
# Usage: scripts/dev.sh [--own | --fresh] [--build-only] [--background]
# Opens with notes and progress of its own, which begin empty and are kept between runs.
# --own opens those the installed app uses. --fresh starts the trial ones over.
# --background returns at once and needs no terminal: messages go to target/dev/dev.log, and a failed build is announced.
set -eu
cd "$(dirname "$0")/.."
again="" own="" open=1 background=""
for a in "$@"; do case "$a" in --build-only) open="";; --fresh) again=1;; --own) own=1;; --background) background=1;; *) echo "unknown option $a" >&2; exit 2;; esac; done
[ -z "$own" ] || [ -z "$again" ] || { echo "--own does not go with --fresh" >&2; exit 2; }

# Kept apart from cargo's own output.
out="$PWD/target/dev" stamp="$PWD/target/dev/.built"
say() { [ -z "${VESPER_DEV_NOTIFY:-}" ] || ! command -v osascript >/dev/null || osascript -e "display notification \"$1\" with title \"Vesper\"" || true; }
if [ -n "$background" ]; then
  mkdir -p "$out"
  # A session of its own, so closing the terminal does not close Vesper.
  VESPER_DEV_NOTIFY=1 perl -MPOSIX -e 'fork and exit; POSIX::setsid(); exec @ARGV or die "$!\n"' \
    "$PWD/scripts/dev.sh" ${own:+--own} ${again:+--fresh} $([ -n "$open" ] || echo --build-only) </dev/null >"$out/dev.log" 2>&1
  exit 0
fi
fresh() {
  [ -f "$stamp" ] && [ -x "$out/Vesper" ] || return 1
  # Folders count too, so a deleted file is noticed.
  [ -z "$(find Cargo.toml Cargo.lock .cargo build.rs src assets data web/fonts packaging scripts/dev.sh -newer "$stamp" -print | head -1)" ]
}
if fresh; then echo "Up to date"; else
  mkdir -p "$out"
  say "Building the latest version"
  trap 'rm -f "$out/.started.$$"; say "The build failed. See target/dev/dev.log"' EXIT
  # Dated from before the build, so an edit made while it runs is built next time.
  touch "$out/.started.$$"
  # A build folder of its own: worktrees may share the usual one, and another branch built there at the same time gets mixed in.
  CARGO_BUILD_BUILD_DIR="$out/build" CARGO_TARGET_DIR="$out/target" cargo build --bin bible-app
  # Replaced by renaming, so a copy that is still open is not disturbed.
  cp "$out/target/debug/bible-app" "$out/Vesper.new.$$"; mv -f "$out/Vesper.new.$$" "$out/Vesper"
  mv -f "$out/.started.$$" "$stamp"
  trap - EXIT
fi
[ -n "$open" ] || exit 0
pkill -f "^$out/Vesper\$" 2>/dev/null && sleep 0.5 || true
if [ -z "$own" ]; then
  case "$(uname)" in
    Darwin) base="$HOME/Library/Application Support";;
    *) base="${XDG_DATA_HOME:-$HOME/.local/share}";;
  esac
  export VESPER_DATA_DIR="$base/Vesper Trial"
  # Vesper keeps everything in this one folder; it is made again empty.
  [ -z "$again" ] || rm -rf "$VESPER_DATA_DIR/bible-app"
else
  unset VESPER_DATA_DIR
fi
exec "$out/Vesper"

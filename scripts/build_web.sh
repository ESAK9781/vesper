#!/usr/bin/env bash
# Builds the site exactly as GitHub Pages serves it:
#   dist/        the Vesper web app
#   dist/about/  the website (docs/)
# Needs the wasm32-unknown-unknown target and wasm-bindgen-cli at the version
# pinned in Cargo.toml. wasm-opt (binaryen) is optional and makes it smaller.
set -euo pipefail
cd "$(dirname "$0")/.."

out="${1:-dist}"
profile="${PROFILE:-web}"
cargo build --lib --profile "$profile" --target wasm32-unknown-unknown

rm -rf "$out"
mkdir -p "$out/about"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name vesper \
  "target/wasm32-unknown-unknown/$profile/bible_app.wasm"
if [ "$profile" = web ] && command -v wasm-opt >/dev/null; then
  wasm-opt -Os --all-features "$out/vesper_bg.wasm" -o "$out/vesper_bg.wasm"
fi

cp -R web/fonts "$out/fonts"
mkdir "$out/paintings"
cp assets/paintings/*.webp "$out/paintings/"
cp web/manifest.webmanifest web/icon-*.png "$out/"
cp assets/logo.svg "$out/"
cp -R docs/. "$out/about/"

# Name the offline cache after the content, so every deploy replaces it.
version="$(cat "$out/vesper_bg.wasm" "$out/vesper.js" web/index.html | shasum -a 256 | cut -c1-12)"
sed "s/__VERSION__/$version/" web/sw.js > "$out/sw.js"
python3 - "$out" <<'PY'
import pathlib, sys
out = pathlib.Path(sys.argv[1])
logo = pathlib.Path("assets/logo.svg").read_text()
page = pathlib.Path("web/index.html").read_text().replace("<!--LOGO-->", logo)
(out / "index.html").write_text(page)
PY
touch "$out/.nojekyll"
ls -lh "$out"

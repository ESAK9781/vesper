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
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/$profile/bible_app.wasm"
if [ "$profile" = web ] && command -v wasm-opt >/dev/null; then
  # Only features every current browser has; --all-features would also write
  # formats that browsers do not read yet.
  wasm-opt -Os --mvp-features \
    --enable-bulk-memory --enable-bulk-memory-opt --enable-call-indirect-overlong \
    --enable-multivalue --enable-mutable-globals --enable-nontrapping-float-to-int \
    --enable-reference-types --enable-sign-ext \
    "$out/vesper_bg.wasm" -o "$out/vesper_bg.wasm"
fi
# Never publish a module a browser engine refuses.
if command -v node >/dev/null; then
  node -e 'WebAssembly.compile(require("fs").readFileSync(process.argv[1])).catch((e) => { console.error(e.message); process.exit(1); })' \
    "$out/vesper_bg.wasm"
fi

cp -R web/fonts "$out/fonts"
mkdir "$out/paintings"
cp assets/paintings/*.webp "$out/paintings/"
cp web/manifest.webmanifest web/icon-*.png "$out/"
cp assets/logo.svg "$out/"
cp -R docs/. "$out/about/"

# Every deploy gets its own name, for the files and for the offline cache.
version="$(cat "$out/vesper_bg.wasm" "$out/vesper.js" web/index.html web/sw.js | shasum -a 256 | cut -c1-12)"
python3 - "$out" "$version" <<'PY'
import pathlib, sys
out, version = pathlib.Path(sys.argv[1]), sys.argv[2]
logo = pathlib.Path("assets/logo.svg").read_text()
for name in ("index.html", "sw.js"):
    page = pathlib.Path("web", name).read_text()
    (out / name).write_text(page.replace("<!--LOGO-->", logo).replace("__VERSION__", version))
PY
touch "$out/.nojekyll"
ls -lh "$out"

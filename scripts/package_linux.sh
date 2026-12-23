#!/usr/bin/env bash
# Builds the Linux release for this machine's architecture into dist-linux/:
#   Vesper-linux-x86_64.AppImage (or -aarch64)
# It is both what people download and what the self-updater does.
# Needs squashfs-tools, patchelf and the headers of libxkbcommon and
# libxkbcommon-x11. The result runs on systems with this one's glibc or newer.
#
#   VESPER_PROFILE=dev         use another cargo profile
#   VESPER_OUT=some/dir        write somewhere other than dist-linux
set -euo pipefail
cd "$(dirname "$0")/.."

arch="$(uname -m)"
profile="${VESPER_PROFILE:-release}"
out="${VESPER_OUT:-dist-linux}"
target_dir="${CARGO_TARGET_DIR:-target}"
app_id=io.github.esak9781.vesper
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

# The program that mounts and starts the image; it needs no libfuse.
runtime_url="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch"
case "$arch" in
  x86_64) runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64) runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "no AppImage runtime for $arch" >&2; exit 1 ;;
esac

cargo build --locked --bin bible-app --profile "$profile"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
app="$work/AppDir"
icons="$app/usr/share/icons/hicolor/256x256/apps"
mkdir -p "$app/usr/bin" "$app/usr/lib" "$app/usr/share/applications" "$app/usr/share/doc/vesper" "$icons"
install -m 755 "$target_dir/${profile/#dev/debug}/bible-app" "$app/usr/bin/vesper"
cp packaging/linux/vesper.png "$icons/$app_id.png"
cp "packaging/linux/$app_id.desktop" "$app/usr/share/applications/"
cp web/fonts/OFL-*.txt "$app/usr/share/doc/vesper/"
ln -s "usr/share/applications/$app_id.desktop" "$app/$app_id.desktop"
ln -s "usr/share/icons/hicolor/256x256/apps/$app_id.png" "$app/$app_id.png"
ln -s "$app_id.png" "$app/.DirIcon"
ln -s usr/bin/vesper "$app/AppRun"

# Everything else it links to is part of any desktop.
ldd "$app/usr/bin/vesper"
ldd "$app/usr/bin/vesper" | awk '$1 ~ /^lib(xkbcommon|xcb-xkb)/ && $3 ~ /^\// { print $3 }' |
  while read -r lib; do cp -L "$lib" "$app/usr/lib/"; done
for lib in "$app"/usr/lib/*; do patchelf --set-rpath '$ORIGIN' "$lib"; done
patchelf --set-rpath '$ORIGIN/../lib' "$app/usr/bin/vesper"

curl -fsSL --retry 5 --retry-all-errors -o "$work/runtime" "$runtime_url"
echo "$runtime_sha  $work/runtime" | sha256sum -c --quiet
mksquashfs "$app" "$work/image" -root-owned -noappend -comp zstd -quiet -no-progress

rm -rf "$out"
mkdir -p "$out"
image="$out/Vesper-linux-$arch.AppImage"
cat "$work/runtime" "$work/image" > "$image"
chmod 755 "$image"

echo "Vesper $version ($arch), needs glibc $(objdump -T "$app/usr/bin/vesper" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)"
ls -lh "$out"

#!/usr/bin/env bash
# Builds the Mac release into dist-mac/:
#   Vesper.app            universal, ad-hoc signed
#   Vesper.dmg            what people download
#   Vesper-macos.tar.gz   what the self-updater downloads (src/update.rs)
# Needs only the Command Line Tools and both Apple Rust targets.
#
#   VESPER_ARCHS=arm64         build one architecture (quick local runs)
#   VESPER_PROFILE=dev         use another cargo profile
#   VESPER_OUT=some/dir        write somewhere other than dist-mac
set -euo pipefail
cd "$(dirname "$0")/.."

archs="${VESPER_ARCHS:-arm64 x86_64}"
profile="${VESPER_PROFILE:-release}"
out="${VESPER_OUT:-dist-mac}"
min_os=12.0
bundle_id=io.github.esak9781.vesper
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
target_dir="${CARGO_TARGET_DIR:-target}"
export MACOSX_DEPLOYMENT_TARGET="$min_os" COPYFILE_DISABLE=1

targets=()
for arch in $archs; do
  targets+=(--target "${arch/arm64/aarch64}-apple-darwin")
done
cargo build --locked --bin bible-app --profile "$profile" "${targets[@]}"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
app="$work/Vesper.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

binaries=()
for arch in $archs; do
  binaries+=("$target_dir/${arch/arm64/aarch64}-apple-darwin/${profile/#dev/debug}/bible-app")
done
lipo -create "${binaries[@]}" -output "$app/Contents/MacOS/Vesper"

icons="$work/Vesper.iconset"
mkdir "$icons"
for size in 16 32 128 256 512; do
  sips -z $size $size packaging/macos/icon-1024.png --out "$icons/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) packaging/macos/icon-1024.png --out "$icons/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Vesper.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>Vesper</string>
  <key>CFBundleExecutable</key><string>Vesper</string>
  <key>CFBundleIconFile</key><string>Vesper</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Vesper</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.reference</string>
  <key>LSMinimumSystemVersion</key><string>$min_os</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
plutil -lint -s "$app/Contents/Info.plist"

codesign --force --deep -s - "$app"
codesign --verify --deep --strict "$app"

rm -rf "$out"
mkdir -p "$out"
tar --no-xattrs -czf "$out/Vesper-macos.tar.gz" -C "$work" Vesper.app

mkdir "$work/dmg"
cp -R "$app" "$work/dmg/"
ln -s /Applications "$work/dmg/Applications"
# hdiutil is now and then told the disk is busy on shared CI machines.
for attempt in 1 2 3 4 5; do
  hdiutil create -quiet -ov -volname Vesper -fs HFS+ -format UDZO \
    -srcfolder "$work/dmg" "$out/Vesper.dmg" && break
  [ "$attempt" -lt 5 ] || exit 1
  sleep $((attempt * 2))
done

cp -R "$app" "$out/"
echo "Vesper $version ($(lipo -archs "$out/Vesper.app/Contents/MacOS/Vesper"))"
ls -lh "$out"

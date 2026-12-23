#!/usr/bin/env bash
# Builds the Mac release into dist-mac/, on Linux:
#   Vesper.app            universal, ad-hoc signed
#   Vesper.dmg            what people download
#   Vesper-macos.tar.gz   what the self-updater downloads (src/update.rs)
# Needs both Apple Rust targets, clang, llvm-lipo, mkfs.hfsplus, jq, and the folder
# that scripts/mac_tools.sh fills, named by VESPER_MAC_TOOLS.
set -euo pipefail
cd "$(dirname "$0")/.."

tools="$(realpath "${VESPER_MAC_TOOLS:?run scripts/mac_tools.sh <folder> and name the folder here}")"
out=dist-mac
min_os=12.0
bundle_id=io.github.esak9781.vesper
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
target_dir="${CARGO_TARGET_DIR:-target}"
export MACOSX_DEPLOYMENT_TARGET="$min_os" SDKROOT="$tools/sdk"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# rustup brings the linker, and the frameworks to link against are in the SDK.
# Away from a Mac, rustc marks the app as made with the SDK of the oldest macOS
# it runs on, and macOS would give it the window style of that time.
# Its path stays the same, or cargo would compile everything again.
mkdir -p "$target_dir"
linker="$(realpath "$target_dir")/mac-linker"
cat > "$linker" <<LINKER
#!/usr/bin/env bash
args=("\$@")
for i in "\${!args[@]}"; do
  if [ "\${args[i]}" = -platform_version ]; then args[i+3]=$(jq -r .Version "$SDKROOT/SDKSettings.json"); fi
done
exec "$(rustc --print sysroot)/lib/rustlib/$(rustc --print host-tuple)/bin/rust-lld" "\${args[@]}"
LINKER
chmod +x "$linker"
targets=(aarch64-apple-darwin x86_64-apple-darwin)
flags=()
for target in "${targets[@]}"; do
  flags+=(--target "$target" --config "target.$target.linker='$linker'" \
    --config "target.$target.rustflags=['-Clinker-flavor=ld64.lld']")
  # The C in `ring`.
  export "CC_${target//-/_}=clang" "AR_${target//-/_}=llvm-ar" \
    "CFLAGS_${target//-/_}=-isysroot $SDKROOT"
done

# gpui_platform_apple prepares its shaders only when it is built *on* a Mac,
# though it needs nothing from one. Build a copy that does so for any host.
patched="$target_dir/mac-on-linux"
manifest() { cargo metadata --locked --format-version 1 | jq -r ".packages[] | select(.name == \"$1\") | .manifest_path"; }
rm -rf "$patched"
mkdir -p "$patched"
cp -R "$(dirname "$(manifest gpui_platform_apple)")" "$patched/gpui_platform_apple"
ln -s "$(dirname "$(manifest gpui)")" "$patched/gpui"
mac_only='cfg(any(target_os = "macos", target_os = "ios"))'
sed -i "s/^ *#\[$mac_only\]$//" "$patched/gpui_platform_apple/build.rs"
sed -i "s/^\[target\.'$mac_only'\.build-dependencies/[build-dependencies/" "$patched/gpui_platform_apple/Cargo.toml"
if ! grep -q '^\[build-dependencies' "$patched/gpui_platform_apple/Cargo.toml" || grep -q 'cfg(any(target_os' "$patched/gpui_platform_apple/build.rs"; then
  echo "gpui_platform_apple has changed; look at its build.rs and adapt this script" >&2
  exit 1
fi
# A local copy has no source or checksum in Cargo.lock. Everything else stays locked.
cp Cargo.lock "$work/Cargo.lock"
trap 'cp "$work/Cargo.lock" Cargo.lock; rm -rf "$work"' EXIT
sed -i '/^name = "gpui_platform_apple"$/,/^dependencies/{/^source = /d;/^checksum = /d}' Cargo.lock
flags+=(--config "patch.crates-io.gpui_platform_apple.path='$(realpath "$patched/gpui_platform_apple")'")

cargo build --locked --bin bible-app --release "${flags[@]}"

app="$work/Vesper.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
binaries=("${targets[@]/#/$target_dir/}")
llvm-lipo -create "${binaries[@]/%//release/bible-app}" -output "$app/Contents/MacOS/Vesper"
cp packaging/macos/Vesper.icns "$app/Contents/Resources/"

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

"$tools/bin/rcodesign" sign "$app"

rm -rf "$out"
mkdir -p "$out"
tar --owner=0 --group=0 --numeric-owner -czf "$out/Vesper-macos.tar.gz" -C "$work" Vesper.app

mkdir "$work/dmg"
cp -R "$app" "$work/dmg/"
image="$work/Vesper.img"
truncate -s "$(($(du -sm "$work/dmg" | cut -f1) + 16))M" "$image"
mkfs.hfsplus -v Vesper "$image" > /dev/null
"$tools/bin/hfsplus" "$image" addall "$work/dmg" > /dev/null
"$tools/bin/hfsplus" "$image" symlink Applications /Applications > /dev/null
"$tools/bin/dmg" build "$image" "$out/Vesper.dmg" > /dev/null

cp -R "$app" "$out/"
echo "Vesper $version ($(llvm-lipo -archs "$out/Vesper.app/Contents/MacOS/Vesper"))"
ls -lh "$out"

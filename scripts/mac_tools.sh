#!/usr/bin/env bash
# Fetches what package_macos.sh needs to build the Mac app on x86-64 Linux:
#   mac_tools.sh <folder>
# Everything is pinned. To change a version, change its checksum too.
# Needs curl, git, cmake, a C compiler, and the zlib and OpenSSL headers.
set -euo pipefail
tools="$1"
sdk=26.1
sdk_sha=beee7212d265a6d2867d0236cc069314b38d5fb3486a6515734e76fa210c784c
rcodesign=0.29.0
rcodesign_sha=dbe85cedd8ee4217b64e9a0e4c2aef92ab8bcaaa41f20bde99781ff02e600002
libdmg=fa1f1561cad074f5bd75811d3914a4d6191679e1

wanted="$sdk_sha $rcodesign_sha $libdmg"
if [ "$(cat "$tools/versions" 2>/dev/null)" = "$wanted" ]; then
  echo "Mac tools are already here"
  exit 0
fi
rm -rf "$tools"
mkdir -p "$tools/bin" "$tools/sdk"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fetch() { # <url> <sha256> <file>
  curl -fsSL --retry 3 -o "$work/$3" "$1"
  echo "$2  $work/$3" | sha256sum --check --quiet
}

fetch "https://github.com/joseluisq/macosx-sdks/releases/download/$sdk/MacOSX$sdk.sdk.tar.xz" "$sdk_sha" sdk.tar.xz
tar -xJf "$work/sdk.tar.xz" -C "$tools/sdk" --strip-components=1

name="apple-codesign-$rcodesign-x86_64-unknown-linux-musl"
fetch "https://github.com/indygreg/apple-platform-rs/releases/download/apple-codesign/$rcodesign/$name.tar.gz" "$rcodesign_sha" rcodesign.tar.gz
tar -xzf "$work/rcodesign.tar.gz" -C "$tools/bin" --strip-components=1 "$name/rcodesign"

git init -q "$work/libdmg"
git -C "$work/libdmg" fetch -q --depth 1 https://github.com/mozilla/libdmg-hfsplus "$libdmg"
git -C "$work/libdmg" checkout -q FETCH_HEAD
cmake -S "$work/libdmg" -B "$work/build" -DCMAKE_BUILD_TYPE=Release > /dev/null
cmake --build "$work/build" --parallel --target dmg-bin hfsplus > "$work/build.log" 2>&1 || { cat "$work/build.log"; exit 1; }
cp "$work/build/dmg/dmg" "$work/build/hfs/hfsplus" "$tools/bin/"

echo "$wanted" > "$tools/versions"

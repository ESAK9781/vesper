#!/usr/bin/env bash
# Signs an APK with Vesper's key, and refuses any other key: a phone only
# installs an update that is signed like the version it has.
#   ANDROID_KEYSTORE=<key.jks> ANDROID_KEYSTORE_PASSWORD_FILE=<file> sign_android.sh <in> <out>
set -euo pipefail
cd "$(dirname "$0")/.."

tools="$(ls -d "$ANDROID_HOME"/build-tools/*/ | sort -V | tail -1)"
"$tools/apksigner" sign --ks "$ANDROID_KEYSTORE" --ks-key-alias vesper \
  --ks-pass "file:$ANDROID_KEYSTORE_PASSWORD_FILE" --v4-signing-enabled false --out "$2" "$1"
found="$("$tools/apksigner" verify --print-certs "$2" | sed -n 's/.*certificate SHA-256 digest: //p' | head -1)"
if [ "$found" != "$(cat android/signing-certificate.sha256)" ]; then
  rm -f "$2"
  echo "This is not the key that Vesper is signed with." >&2
  exit 1
fi

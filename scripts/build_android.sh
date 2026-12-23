#!/usr/bin/env bash
# Builds the Android app: dist-android/Vesper-unsigned.apk, and with a key also
# the finished dist-android/Vesper.apk (see scripts/sign_android.sh).
# Needs a JDK (17 or later), ANDROID_HOME, and what build_web.sh needs.
set -euo pipefail
cd "$(dirname "$0")/.."

web=android/app/build/web/web
scripts/build_web.sh dist
rm -rf "$web"
mkdir -p "$(dirname "$web")"
cp -R dist "$web"
# The website, and what only matters in a browser.
rm -rf "$web/about" "$web/sw.js" "$web/manifest.webmanifest" "$web/.nojekyll" "$web"/icon-*.png

android/gradlew -p android --console=plain "${GRADLE_TASKS:-:app:assembleRelease}"

mkdir -p dist-android
rm -f dist-android/*.apk
cp android/app/build/outputs/apk/release/app-release-unsigned.apk dist-android/Vesper-unsigned.apk
if [ -n "${ANDROID_KEYSTORE:-}" ]; then
  scripts/sign_android.sh dist-android/Vesper-unsigned.apk dist-android/Vesper.apk
fi
ls -lh dist-android

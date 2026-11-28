#!/bin/bash
# Builds the personal fork as "Anarlog Joao.app" (bundle id com.asp-j.anarlog).
#
# The binary is built without ANARLOG_CHANNEL, so it can only open a sandbox profile and
# never the shipping app's app.db. Its profile is ~/Library/Application Support/anarlog-joao.
# The bundle declares no URL schemes, so links keep opening the installed Anarlog.
#
#   apps/desktop-gpui/packaging/fork/build-fork.sh            # release build + bundle
#   PROFILE=debug apps/desktop-gpui/packaging/fork/build-fork.sh
set -euo pipefail

FORK_DIR="$(cd "$(dirname "$0")" && pwd)"
APP_DIR="$(cd "$FORK_DIR/../.." && pwd)"
REPO="$(cd "$APP_DIR/../.." && pwd)"
PROFILE="${PROFILE:-release}"
VERSION="${VERSION:-2.0.3}"
NAME="Anarlog Joao"
IDENTIFIER="com.asp-j.anarlog"
# The build cache is tens of GB; CARGO_TARGET_DIR can point it at another disk.
TARGET="${CARGO_TARGET_DIR:-$APP_DIR/target}"
OUT="$TARGET/fork/$NAME.app"

cd "$APP_DIR"
export PATH="$FORK_DIR/swift-shim:$PATH"
export ANARLOG_SANDBOX_DIR="Library/Application Support/anarlog-joao"
export APP_VERSION="$VERSION"
# Telemetry stays off: without a channel and without these keys compiled in, PostHog and
# Sentry never start. Drop them here so a value in the caller's shell cannot bake one in.
unset ANARLOG_CHANNEL POSTHOG_API_KEY SENTRY_DSN
# Swift bridge crates only link when built with debuginfo (see Cargo.toml).
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
# The interface is translated while building: translate.py rewrites the string literals of
# src/ with the language pack and the English sources are put back afterwards, whatever
# happens. LANG_PACK=none builds the app in English.
LANG_PACK="${LANG_PACK:-pt-BR}"
if [ "$LANG_PACK" != none ]; then
    SRC_COPY="$(mktemp -d)/src"
    cp -cR src "$SRC_COPY"
    restore_sources() {
        rm -rf src
        cp -cR "$SRC_COPY" src
        rm -rf "$(dirname "$SRC_COPY")"
    }
    trap restore_sources EXIT
    python3 "$FORK_DIR/translate.py" apply src "$FORK_DIR/$LANG_PACK.json"
fi
if [ "$PROFILE" = release ]; then
    cargo build --locked --release
else
    cargo build --locked
fi
if [ "$LANG_PACK" != none ]; then
    restore_sources
    trap - EXIT
fi

rm -rf "$OUT"
mkdir -p "$OUT/Contents/MacOS" "$OUT/Contents/Resources"
cp "$TARGET/$PROFILE/desktop-gpui" "$OUT/Contents/MacOS/anarlog-joao"
# MLX loads its Metal library from beside the executable.
if [ -f "$TARGET/$PROFILE/mlx.metallib" ]; then
    cp "$TARGET/$PROFILE/mlx.metallib" "$OUT/Contents/MacOS/"
fi
cp "$REPO/apps/desktop/src-tauri/icons/stable/icon.icns" "$OUT/Contents/Resources/AppIcon.icns"
cp -R "$REPO/apps/desktop/src-tauri/resources/notification-icons" "$OUT/Contents/Resources/"
# The app icons Settings can switch between, under the names the binary looks for.
mkdir -p "$OUT/Contents/Resources/icons"
for icon in "$REPO"/apps/desktop/src-tauri/resources/*/AppIcon.icns; do
    cp "$icon" "$OUT/Contents/Resources/icons/$(basename "$(dirname "$icon")").icns"
done
# SwiftPM resource bundles of the on-device transcription packages; without a copy here
# they would only be found in this checkout's build folder.
for bundle in "$TARGET/$PROFILE"/build/*/out/swift-rs/*/*/*/*.bundle; do
    [ -d "$bundle" ] && cp -R "$bundle" "$OUT/Contents/Resources/"
done

cat > "$OUT/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>$NAME</string>
    <key>CFBundleDisplayName</key><string>$NAME</string>
    <key>CFBundleIdentifier</key><string>$IDENTIFIER</string>
    <key>CFBundleExecutable</key><string>anarlog-joao</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>LSMinimumSystemVersion</key><string>14.2</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSMicrophoneUsageDescription</key>
    <string>This app requires access to your microphone to record your voice during the meeting.</string>
    <key>NSAudioCaptureUsageDescription</key>
    <string>This app requires access to the system audio to record voice from other participants in the meeting.</string>
    <key>NSSpeechRecognitionUsageDescription</key>
    <string>This app uses on-device speech recognition to transcribe your meetings.</string>
    <key>NSContactsUsageDescription</key>
    <string>Anarlog uses your contacts to match calendar attendees with names and email addresses saved on your Mac.</string>
    <key>NSCalendarsFullAccessUsageDescription</key>
    <string>This app requires access to your calendar to read events.</string>
    <key>NSRemindersFullAccessUsageDescription</key>
    <string>This app requires access to your reminders to sync and manage tasks.</string>
    <key>NSLocalNetworkUsageDescription</key>
    <string>This app requires access to your local network to function properly.</string>
</dict>
</plist>
PLIST

# Ad-hoc signature with shipping's entitlements, so macOS can grant microphone access.
codesign --force --deep --sign - \
    --entitlements "$REPO/apps/desktop/src-tauri/Entitlements.plist" "$OUT"
codesign --verify --strict "$OUT"
echo "Built: $OUT"

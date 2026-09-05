#!/bin/zsh
# Build and run the app. The one command to run after changing anything.
#
# Usage: scripts/dev.sh [debug|release]      (default: debug, for fast rebuilds)
#
# By default this runs the app from dist/ and touches nothing outside the
# repository. Installing to /Applications is opt-in, because where someone's
# built app ends up is their business, not this script's:
#
#     echo 'INSTALL=1' > scripts/dev.local     # git-ignored, personal
#
# or per-invocation:
#
#     RAZERSTREAM_DEV_INSTALL=1 scripts/dev.sh
#
# Why it is worth opting in: macOS ties Accessibility and Automation grants to
# an app's path as well as its signature, so a copy in dist/ and a copy in
# /Applications are two different apps as far as permissions go. Either
# location works, but mixing them does not — the symptom is a permission that
# reads as enabled in System Settings while the app insists it is missing.
set -e

CONFIG="${1:-debug}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# Personal, git-ignored preferences.
[ -f "$ROOT/scripts/dev.local" ] && source "$ROOT/scripts/dev.local"
INSTALL="${RAZERSTREAM_DEV_INSTALL:-${INSTALL:-0}}"

# The running copy holds the deck's serial port; leaving it open would make the
# new build look like the device is missing.
if pgrep -f "RazerStream.app/Contents/MacOS/RazerStream" >/dev/null; then
    echo "Quitting the running copy…"
    osascript -e 'quit app "RazerStream"' 2>/dev/null \
        || pkill -f "RazerStream.app/Contents/MacOS/RazerStream" || true
    sleep 2
fi

if [ "$INSTALL" = "1" ]; then
    "$ROOT/scripts/make_app.sh" "$CONFIG" install
    APP="/Applications/RazerStream.app"
else
    "$ROOT/scripts/make_app.sh" "$CONFIG"
    APP="$ROOT/dist/RazerStream.app"
fi

echo "Launching $APP"
open "$APP"

# Worth surfacing: a rebuild that quietly changes identity, or loses the
# entitlement, is what invalidates permission grants.
echo
echo "Signed as: $(codesign -dv "$APP" 2>&1 | awk -F= '/^TeamIdentifier/ {print $2}')"
if codesign -d --entitlements - "$APP" 2>/dev/null | grep -q apple-events; then
    echo "Apple Events entitlement: present (osascript actions will work)"
else
    echo "Apple Events entitlement: MISSING — osascript actions will fail"
fi
[ "$INSTALL" = "1" ] || echo "Running from dist/. To install instead: echo 'INSTALL=1' > scripts/dev.local"

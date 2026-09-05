#!/bin/zsh
# Build, install to /Applications, and relaunch. The one command to run after
# changing anything.
#
# Installing every time is not just convenience. macOS ties Accessibility and
# Automation grants to an app's path as well as its signature, so a build left
# in dist/ is a different app to the one that was granted in /Applications:
# permissions look enabled while the app insists they are missing. Keeping a
# single installed copy avoids that entirely.
#
# Usage: scripts/dev.sh [debug|release]      (default: debug, for fast rebuilds)
set -e

CONFIG="${1:-debug}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="/Applications/RazerStream.app"

# The running copy holds the deck's serial port; leaving it open would make the
# new build look like the device is missing.
if pgrep -f "RazerStream.app/Contents/MacOS/RazerStream" >/dev/null; then
    echo "Quitting the running copy…"
    osascript -e 'quit app "RazerStream"' 2>/dev/null || pkill -f "RazerStream.app/Contents/MacOS/RazerStream" || true
    sleep 2
fi

"$ROOT/scripts/make_app.sh" "$CONFIG" install

echo "Launching…"
open "$APP"

# Worth knowing when a rebuild silently changes identity: that is what
# invalidates the permission grants.
echo
echo "Signed as: $(codesign -dv "$APP" 2>&1 | awk -F= '/^TeamIdentifier/ {print $2}')"
if codesign -d --entitlements - "$APP" 2>/dev/null | grep -q apple-events; then
    echo "Apple Events entitlement: present (osascript actions will work)"
else
    echo "Apple Events entitlement: MISSING — osascript actions will fail"
fi

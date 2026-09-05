# RazerStream

[![CI](https://github.com/ShoelessTim/RazerStream/actions/workflows/ci.yml/badge.svg)](https://github.com/ShoelessTim/RazerStream/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/ShoelessTim/RazerStream)](https://github.com/ShoelessTim/RazerStream/releases/latest)

A native macOS app for the **Razer Stream Controller** (the 8-button, 6-knob,
touchscreen macro deck) and the **Razer Stream Controller X** (its 15-key
sibling) — hardware Loupedeck built and Logitech orphaned. When the official
software was retired the hardware still worked; this project talks to it
directly so the devices keep living.

RazerStream is faster and lighter than the app it replaces, and it is a
community project; fork it, extend it, send pull requests.

**Current release: [v1.7.3](https://github.com/ShoelessTim/RazerStream/releases/tag/v1.7.3)**

Not affiliated with Razer, Loupedeck, or Logitech.

## Features

- Both decks supported, each driven as the hardware it actually is: the
  Stream Controller's 12 touchscreen tiles, 6 rotary encoders (turn and
  press), and 8 physical buttons with color LEDs; or the Stream Controller X's
  15 physical LCD keys. The app detects which is plugged in and reshapes the
  window, the device pushes, and the editor to match
- Draw labels, colors, SF Symbols icons, or custom images to any tile or knob;
  a searchable icon library of 12,387 bundled icons (SF Symbols, plus Lucide,
  Bootstrap, Tabler, and Simple Icons for brand logos), your own folders of
  PNG/SVG files, and a Recent tab
- Behavior modes per control: tap, toggle (stateful, like play/pause),
  momentary (hold), and shift (hold to reveal another page)
- Actions: open app, open URL, shell command, AppleScript, keystroke (record it
  or build it from modifiers plus a key), media keys, volume with the native
  on-screen HUD, screen brightness, button LED brightness, page navigation,
  show the app window, and **macros** (ordered multi-step sequences with
  optional delays between steps)
- **macOS features** ready to assign: screenshots (selection, screen, window,
  to clipboard), Mission Control, App Windows, Spotlight, Launchpad, Mac
  display brightness, keyboard backlight, lock screen, screen saver, sleep
  display, force quit, empty trash, and dark mode
- Button LED colours with named presets and an explicit Off; the physical
  button lights up as you pick, at the brightness it will really be
- Knob rotation presets: Volume, Screen Brightness, Button LED Brightness,
  Screen + LED Brightness, Page Navigation, Track skip, and Mouse Scroll
  (vertical or horizontal) are each a single choice instead of hand-wiring
  clockwise and counterclockwise separately, with one Settings toggle to flip
  which direction counts as "up" for all of them; fast turns step further.
- Pin a knob or a physical button so its config is shared across every page
  instead of being set up page by page; the status light is left alone
- Multiple pages per profile (sidebar +/- to add or remove); switch manually,
  use shift-hold layers, or let RazerStream switch pages automatically based
  on which app is frontmost
- Live tiles that redraw themselves: a clock, a CPU/RAM usage meter, and
  disk free space on a chosen volume (bars on tiles; pie charts on knob strips)
- Haptic feedback on press (device-dependent), with a pattern picker
- Idle dimming: screen and button LEDs fade after inactivity and wake on any
  input; the status light is never touched, so connection state always
  stays visible
- Export or import a single profile as a standalone `.razerstream` file;
  importing asks whether to add its pages to the profile you are on or keep
  it as a separate profile, and Settings > History lists every profile you
  have so you can switch between them
- Import your existing Loupedeck profiles: pages, labels, and every action with
  an equivalent here come across, appended to your current profile, with a
  review step showing exactly what needs reassigning first
- Copy a device report (Settings > Device) if you own a deck this app does not
  drive yet, so support for it can be added
- Profile version history (autosave snapshots) in place of undo/redo
- Native color panel (crayons included), dark mode that follows the system,
  launch at login, and a device self-test with LED sweep and screen pattern

## What's new in 1.7.3

- **Pin a physical button across pages.** Buttons get the same "same on every
  page" toggle the knobs already had, so a button you always want to mean the
  same thing only has to be set up once. The status light is untouched.
- **Importing a `.razerstream` file asks where it should go:** add its pages
  to the profile you are on, or keep it as a separate profile. It used to
  silently do the second, which looked exactly like losing your layout if you
  organise your deck as pages.
- **A profile list in Settings > History**, with switching and deleting. It
  appears once you have more than one profile. Nothing else in the app could
  switch between profiles, so importing or duplicating one was a one-way door.

Full notes: [release v1.7.3](https://github.com/ShoelessTim/RazerStream/releases/tag/v1.7.3).
Docs and FAQ: [project wiki](https://github.com/ShoelessTim/RazerStream/wiki).

## Requirements

- macOS 14 or later
- A Razer Stream Controller (USB VID 0x1532, PID 0x0D06) or a Razer Stream
  Controller X (PID 0x0D09)
- Xcode 16 or later to build from source

## Install (no building required)

With Homebrew:

```sh
brew tap shoelesstim/tap
brew install --cask razerstream
# later:
brew upgrade --cask razerstream
```

Or by hand:

1. Download `RazerStream-v1.7.3.zip` from the
   [latest release](https://github.com/ShoelessTim/RazerStream/releases/latest)
2. Unzip and drag `RazerStream.app` into `/Applications`
3. Double-click to open; releases are Developer ID signed and notarized by
   Apple, so there are no warnings

Either way, grant the Accessibility permission when prompted; keystrokes and
media keys need it.

## Build and run

```sh
./scripts/dev.sh
```

Builds and relaunches the app from `dist/`. That is the whole loop while
working on it; pass `release` for an optimised build.

To have it install to `/Applications` and run from there instead, opt in once:

```sh
echo 'INSTALL=1' > scripts/dev.local     # git-ignored, personal
```

Either location works. What does not work is mixing them: macOS ties
Accessibility and Automation grants to an app's path as well as its signature,
so a copy in `dist/` and a copy in `/Applications` are two different apps as
far as permissions are concerned. The symptom is a permission that reads as
enabled in System Settings while the app insists it is missing. Pick one and
stay with it.

The steps individually, if you want them:

```sh
swift build -c release
./scripts/make_app.sh release install
open /Applications/RazerStream.app
```

`make_app.sh` assembles a signed `RazerStream.app`. Passing `install` copies it
to `/Applications`.

### Signing, and why it matters for permissions

The app drives other apps through AppleScript, which needs the
`com.apple.security.automation.apple-events` entitlement — `make_app.sh`
applies it on every signing path. Without it, "Run script" actions calling
`osascript` fail from the app while working fine from a terminal, because the
app is the responsible process for Apple Events its child scripts send.

Signing falls back through Developer ID, then any development certificate,
then ad hoc. Ad hoc produces a different identity on every build, so macOS
treats each build as a new app and the permission grants go stale. Creating a
self-signed certificate named `RazerStream Dev` in the login keychain (Keychain
Access, Certificate Assistant, "Code Signing" type) gives a stable identity and
avoids the re-granting.

If a grant does go stale, clearing it properly takes more than the minus button
in System Settings:

```sh
tccutil reset Accessibility org.community.razerstream
tccutil reset AppleEvents org.community.razerstream
``` Keystrokes and media keys need the macOS Accessibility
permission; the app shows a prompt and a status chip when it is missing.

There is also a small CLI for poking at the hardware:

```sh
swift run rstream monitor        # print every button, knob, and touch event
swift run rstream test-pattern   # draw a color test to the screen
swift run rstream brightness 7
swift run rstream report         # hardware report for a device-support issue
```

## Project layout

- `Packages/RazerStreamKit` the protocol library, its own standalone Swift
  package; serial transport, WebSocket framing, device commands and events.
  Depend on this alone (by local path, or fork it out) to talk to the
  hardware from any Swift program without pulling in the CLI or the app.
- `Sources/RazerStreamCLI` the `rstream` command-line tool.
- `Sources/RazerStreamApp` the SwiftUI application.
- `PROTOCOL.md` the reverse-engineered wire protocol, documented byte by byte.
- `ROADMAP.md` where this is going.
- [Wiki](https://github.com/ShoelessTim/RazerStream/wiki) install notes, FAQ,
  changelog, and roadmap for contributors.

## Other platforms

The app is macOS only and staying that way, but the project is built to be
ported. `RazerStreamKit` is Foundation plus POSIX serial I/O and is one small
device-discovery shim away from compiling on Linux Swift, which would bring the
`rstream` CLI along nearly for free. The complete wire protocol lives in
[PROTOCOL.md](PROTOCOL.md); a Linux GUI (GTK or Qt) or a Windows app (C# is the
sane choice there) can be built on top of it without ever sniffing a byte.
Contributions on this front are very welcome; see the roadmap.

## Credits

Protocol groundwork stands on the shoulders of the community reverse
engineering efforts, especially the foxxyz/loupedeck project. Thank you.

## License

MIT; see [LICENSE](LICENSE).

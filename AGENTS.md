# RazerStream: agent notes

Read this before any work, with CONTRIBUTING.md for style.

## Two apps in one repo
- The Mac app (Swift, repo root) is the released product. Its branches start from `main`.
- The desktop app (Rust, `desktop/`) drives the deck on Windows and Linux. The Star Citizen deck is `desktop/crates/starcitizen`. Its branches start from the newest open Star Citizen pull request, not from `main`.

## The Star Citizen deck has one job
It controls the ship and shows the ship's state. Trading, cash, contracts and cargo records belong to a separate companion app; do not build them here.

- The deck reads `live.json`, which a local feed writes about once a second. It does not talk to the game. The companion app uses the same feed; do not add a second one.
- `live.json` is shared. Reading a new field is fine. Changing or removing one means changing the feed and the companion app together.
- `layouts/tim.json` is the default layout. The one in use is a separate copy on the owner's machines; never overwrite it without a backup.

## Before you replace the running deck app
The new build must contain everything in the build now running. Check for other open Star Citizen pull requests and combine them first; otherwise a page or a fix disappears.

Run `cargo test -p starcitizen` in `desktop/`, and say plainly what was not tried on a real deck.

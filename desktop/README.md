# RazerStream desktop

The next RazerStream: one app for Windows, macOS and Linux. The shipping Mac app
is still the Swift one at the repo root; this replaces it once it can do as much.

Working today, as a command line tool:

- `deck` drives the Stream Controller: tiles, button lights, knobs, touch
- `games` turns a game's live state into twelve tiles; Elite Dangerous is first
- `rstream-desktop` puts the two together

```sh
cargo run -- monitor             # print every press, turn and touch
cargo run -- elite               # show Elite Dangerous on the deck
cargo run -- preview deck.png    # draw the page to a picture; no deck needed
```

`elite` and `preview` accept the game's folder as a last argument, for players
who moved Saved Games.

Pressing a tile does nothing yet. The Elite readings follow community
documentation of Status.json and have not been checked in the game.

## Star Citizen

Star Citizen support will be a separate free add-on. Cloud Imperium's developer
licence does not allow its SDK inside a general purpose product without written
permission, so none of it belongs in this folder.

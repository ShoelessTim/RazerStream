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

`rstream-starcitizen` drives the deck for Star Citizen with no Logitech or
Loupedeck software: pages of keys and dials from a layout file
(`crates/starcitizen/layouts/tim.json` is the default), sent as ordinary key
presses, one per deliberate press. While you fly, the keys take on the colours,
frame and lettering of the ship's maker, and toggle keys show the ship's real
state (gear, lights, VTOL, doors, power, quantum, missile warning) from a
telemetry file on the same PC. The Targeting page adds live shield bars per
face, hull health, decoy and noise counts, and the round buttons flash red
while a missile is locked on. It only changes the screen. It never talks to
the game and never presses anything on its own, apart from asking VoiceAttack
for a spoken alert if you set one up.

A key that follows the game turns grey when the game says nothing about it: NO
SHIP when you are out of the seat, NO DATA when the readings are over ten
seconds old by the game's own clock, and N/A when this ship does not report it,
or when its reading ignored two presses in a row. Other on/off keys count
presses, and that count is cleared when you leave the ship.

The layout's `follow` section turns the page for you:

| When | Name | Default page |
|---|---|---|
| You sit at a ship's controls | `seated` | Flight |
| You have left them for a few seconds | `on_foot` | On Foot |
| The ship has been down for two seconds | `landed` | Cargo |
| It has been off the ground for two seconds | `took_off` | Flight |
| You switch to mining, salvage, missile, scanning or quantum mode | `mining`, `salvage`, `missiles`, `scanning`, `quantum` | Mining and Targeting (the rest are off) |
| A missile is locked or coming, or the shields or hull take a hit | `under_fire` | Targeting, then back after 15 quiet seconds |

Each move happens once, so a page picked with a round button stays, and the
page never turns within a second and a half of a touch. Leave a name out to
switch that move off. `guns` exists too, but the game reports it for all normal
(SCM) flying, so it does not mean a fight. The game does not report targets or
radar contacts. Knocks with the gear down do not count as `under_fire`, which
has not been seen working in the game yet.

Keys marked `unset` in the layout show dimmed until a key is chosen.

Plug in as many Stream Controllers as you like; there is no set limit, and one
plugged in later joins within a couple of seconds. Each deck has its own page,
and comes back to it next time (kept in `decks.json` in the app's own folder). A new
deck opens on the first page, in the order of the round buttons, that no other
deck has. All decks share one layout and one record of what has been pressed.
If the layout moves pages to follow the game, only the first deck found moves; the
others stay put. Give three or more decks a powered USB hub.

Layouts can carry pictures (`icon`, and `icon_on` while lit) and a `pulse`
colour. The app reads `layout.json` from a "RazerStream Deck" folder on the
Desktop first, then from its own folder, and reloads it the moment it is
saved. The Mac app's Game Deck editor (Device menu, Shift-Command-G) opens and
saves that folder, so a layout built on a Mac reaches the PC through any
folder sync.

```sh
cargo run -p starcitizen -- check                 # load the layout, report mistakes
cargo run -p starcitizen -- preview looks.png     # every ship look; no deck needed
cargo run -p starcitizen -- run                   # drive the deck (Windows sends keys)
cargo run -p starcitizen -- volume                # list each app's volume (Windows)
```

### Spoken alerts

With an `alerts.json` beside `layout.json`, the app watches the same telemetry
file and asks VoiceAttack to run a command when a missile locks on or is fired at you, a shield
face takes a hit or goes down, the hull is damaged, or the shields fill up
again after one was down. What is said is up to the command in VoiceAttack. It works with no deck plugged in.

```json
{
  "voiceattack": "C:\\path\\to\\VoiceAttack.exe",
  "commands": {
    "missile": ["Deck alert incoming missile", "Deck alert brace for impact"],
    "missile_lock": "Deck alert missile lock",
    "shield_hit": "Deck alert shield hit",
    "shield_down_left": "Deck alert left shield down",
    "shield_down": "Deck alert shield down",
    "hull_hit": "Deck alert hull hit",
    "shields_back": "Deck alert shields back"
  }
}
```

An alert with no command stays silent. Give several commands in a list and the
app picks one each time, never the same twice running. `shield_hit` and `shield_down` can end
in `_front`, `_back`, `_left` or `_right`. The same alert stays quiet for ten
seconds after it is spoken, and alerts come at least three seconds apart; a
missile does not wait for that. The file is read when the app starts. Try one
with `rstream-starcitizen alert missile`. Alerts are only as prompt as the
telemetry file.

Close the Logitech software first: only one program can hold the deck. Not
built yet: a target-info key (the game's feed does not report targets).

The right dials set the volume of the PC, the game and Discord. Give a right
dial an `other` job in the layout and pressing it switches between the two; the
last one switches to Apple Music. An app can be turned down once it has made a
sound; until then its reading is two dashes. `rstream-starcitizen volume` lists
the names to use.

Keys are drawn as aircraft push switches in each maker's shape. `icon` picks a
picture from `src/icons.txt`, `legend` is the word that lights in the lower
window, `pulse` makes it breathe while on and `danger` lights it red.

A key with a PNG and no label is drawn as the picture alone, with no frame. The
On Foot pictures are in `design/on-foot`. A dial takes an `icon` from
`src/icons.txt` too; volumes show it inside a ring. Add `"flash": true` to a
`pulse` colour for one bright frame at the top of each glow. The deck buzzes on touches
only, since the buttons and dials already click.

A button set to `next_look` tries on each maker's look in turn, naming it at the
top right, then goes back to following your ship. In the default layout that is
round button 6, and Escape is button 5.

Unofficial; not affiliated with or endorsed by Cloud Imperium Games. It uses no
game artwork, logos or fonts and no Cloud Imperium SDK code.

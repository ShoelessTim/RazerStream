# Razer Stream Controller wire protocol

Everything here was reverse engineered against real hardware (firmware 0.2.8
on the Stream Controller, 0.2.26 on the Stream Controller X). It matches the
Loupedeck Live family; the Razer decks are those devices rebranded. Each of
these cost real debugging time; they are written down so nobody has to bleed
for them again.

Two decks are supported, and they share only the transport and the message
shape. Everything about their geometry and controls differs; see
"Per-device layout" below.

## Identity and transport

- USB vendor 0x1532. Product 0x0D06 is the Stream Controller, 0x0D09 the
  Stream Controller X. **Both report the USB product string "Razer Stream
  Controller"**, so the product ID is the only thing that distinguishes them.
- The device presents as a USB CDC serial port, e.g. `/dev/cu.usbmodemXXXX`.
- Serial config: 9600 baud, 8 data bits, no parity, 1 stop bit (8N1), no flow
  control. Raw mode. Notably one stop bit, not two as some notes claim.
- Use a blocking read on a background thread. A DispatchIO stream treats an
  idle-tty read of 0 as EOF and stops delivering forever; a plain blocking
  `read()` loop avoids that.

## Handshake

The host opens the port and sends a WebSocket upgrade request as plain text:

```
GET /index.html
HTTP/1.1
Connection: Upgrade
Upgrade: websocket
Sec-WebSocket-Key: 123abc

```

The trailing blank line is mandatory; without the final `\n\n` the device never
answers. The device replies with `HTTP/1.1 101 Switching Protocols` and the
usual headers, terminated by `\r\n\r\n`. Wait for that full terminator before
switching the parser to WebSocket frames. After the upgrade, all traffic is
WebSocket binary frames.

## Framing

Both directions use RFC 6455 binary frames (opcode 0x2), first byte 0x82.

- Host to device frames set the MASK bit with an all-zero mask key. Layout for
  a small payload: `82  80|len  00 00 00 00  <payload>`. Masking with zero is a
  no-op, so the payload is sent in the clear; the device still requires the bit.
  Large payloads use `82 FF <8-byte big-endian length> 00 00 00 00 <payload>`.
- Device to host frames are unmasked: `82  len  <payload>` for small payloads.

## Message payload

Inside each frame the protocol message is:

```
byte 0   message length (header + data, capped at 0xFF)
byte 1   command
byte 2   transaction id (cycles 1..255, never 0)
byte 3+  command data
```

### Commands (host to device)

- 0x02 SET_COLOR; data `[buttonID, r, g, b]`. Sets a physical button LED.
- 0x03 SET_SERIAL / serial request.
- 0x07 VERSION request.
- 0x09 SET_BRIGHTNESS; data is a single byte 0..10. A leading 0x00 is read as
  brightness zero and blanks the panel; send exactly one byte.
- 0x0F DRAW; data is the 2-byte display id. Refreshes the screen after a
  framebuffer write.
- 0x10 FRAMEBUFF; see display writes below.
- 0x1B SET_VIBRATION; data `[haptic]`.

### Display writes

One logical display spans the whole screen; id is the two bytes `00 4D` ("\0M")
on both decks. Coordinates select the region, and the panel's size and how it
is divided differ per device — see "Per-device layout" below.

FRAMEBUFF payload:

```
display id   2 bytes   00 4D
x            2 bytes   big-endian
y            2 bytes   big-endian
width        2 bytes   big-endian
height       2 bytes   big-endian
pixels       width*height*2 bytes, RGB565 little-endian
```

Follow every FRAMEBUFF with a DRAW carrying the same display id, or the pixels
stay in the buffer and never appear. Rows are top first; do not flip vertically
or the image comes out upside down. Pace consecutive framebuffer writes about
60 ms apart; blasting all twelve tiles back to back overruns the buffer and
nothing renders.

**Keep each FRAMEBUFF tile-sized.** A single full-panel write (480x270 is
259,200 bytes of pixels) is accepted and drawn, but it wedges the parser: every
command after it is ACKed and ignored until the session is torn down. Draw the
grid one tile at a time. Confirmed on the X by painting the panel in one write
and watching two follow-up writes vanish, while the same content drawn as
fifteen tile writes rendered fine.

## Per-device layout

Geometry is per-device; nothing in this table is shared.

| | Stream Controller (0x0D06) | Stream Controller X (0x0D09) |
|---|---|---|
| Panel | 480x270 | 480x288 |
| Tile grid | 4 x 3 = 12 | 5 x 3 = 15 |
| Tile cell | 90x90 | 96x96 |
| Grid origin x | 60 (past the left knob strip) | 0 (edge to edge) |
| Tile input | touchscreen | physical keys |
| Knobs | 6 (two strips of 3) | none |
| Physical buttons | 8, with colour LEDs | none |
| Haptics | yes | none |

Stream Controller: tile n sits at x = 60 + (n % 4) * 90, y = (n / 4) * 90.
Knob strips are 60x90; left strip x 0, right strip x 420, stacked by row.

Stream Controller X: tile n sits at x = (n % 5) * 96, y = (n / 5) * 96, and the
grid covers the whole 480x288 panel in 96px square cells. No knob strips, no
LEDs.

### The keycap rim, and how not to mismeasure the panel

The X's keys are physical caps over one shared LCD, and each cap's rim hides
roughly 10px around its cell. That margin is easy to mistake for the edge of
the panel, and doing so leads somewhere badly wrong:

- Full-width rules at absolute Y 264 render but 272 and 280 do not, which looks
  like a 270-tall panel. It is not — those rows exist, they are under the rim
  of the bottom row of keycaps.
- Concluding 270 forces a 90px row pitch, which then puts each row 6px further
  out of position than the last. The symptom is a **drift**: identical content
  drawn in every row appears low in row 0, centred in row 1, and high in row 2.

A drift like that means the pitch is wrong. A uniform offset in every row means
the origin or the rim margin is wrong. Measure pitch by drawing the same marker
in all three rows under a candidate pitch and comparing its position *within*
each key: at pitch 90 the marker moved 11% of the key per row, at pitch 96 it
held to about 2%. Writing all three rows as full 96x96 tiles ending at y=288
renders cleanly, which confirms the panel really is 288 tall.

Measure the rim by stepping a bar in from **both opposing edges of the same
key** and averaging: viewing angle shifts the apparent window one way and the
other, so it cancels. Doing it with one edge on one row and the opposite edge
on another row does not cancel and produces nonsense.

Keep meaningful content — labels especially — at least the rim margin inside
the cell, or it renders correctly and is simply never seen.

## Events (device to host)

Same message shape; byte 1 is the event type.

- 0x00 button; data `[id, state]`, state 0 is press, nonzero is release.
- 0x01 knob; data `[id, delta]`, delta is a signed int8.
- 0x4D / 0x52 touch; data `[?, xHi, xLo, yHi, yLo, touchId]`.
- 0x6D / 0x72 touch end; same shape.
- 0x07 version reply; three bytes major, minor, patch.
- 0x03 serial reply; ASCII serial number.

### Control id map (verified on hardware)

**Stream Controller.** The device enumerates knob presses first, then physical
buttons:

- ids 1..3 are the left knobs, top to bottom
- ids 4..6 are the right knobs, top to bottom
- ids 7..14 are the eight physical buttons, left to right

For LEDs, physical button n uses SET_COLOR button id 7 + n. Button 1 (id 7) is
the device status light; the device drives it, so never write it.

**Stream Controller X.** No knobs and no lit buttons, so the whole id space
belongs to its fifteen keys: ids 0x1B..0x29 map to keys 0..14 in row-major
order, five per row. Verified by pressing the corners and centre:

| pressed | id | key |
|---|---|---|
| top-left | 0x1B | 0 |
| top-right | 0x1F | 4 |
| centre | 0x22 | 7 |
| bottom-left | 0x25 | 10 |
| bottom-right | 0x29 | 14 |

Its keys are physical, so they arrive as button events and it emits **no touch
events at all**. SET_COLOR is ACKed on every id but does nothing (no LEDs), and
SET_VIBRATION is never answered (no motor). Both are safe to send and pointless
to send, so the app skips them.

### Command acknowledgements

The device answers each command with a 4-byte message `[04, command, txID,
status]` — `04 10 1e 01` for a FRAMEBUFF, `04 0f 1f 00` for the DRAW after it.
The status byte does not flag out-of-bounds draws: a write past the bottom of
the panel is ACKed exactly like an in-bounds one, so it cannot be used to probe
panel size.

## Session behavior

- The device hands the screen to the host on connect; if the host draws nothing,
  the screen is blank. Hold the session open to keep content on screen.
- On disconnect the read side sees an error or a flood of EOFs; treat that as a
  disconnect, close, and reconnect. The device answers the upgrade handshake
  fresh on each new session.
- Killing a process mid-framebuffer-write can wedge the device parser; a USB
  replug clears it.

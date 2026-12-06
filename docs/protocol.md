# Serial protocol

The Dial and the Mac companion talk over the Dial's USB serial port (CDC), on
the same cable that carries the HID media keys. This file is the contract.
`firmware/src/hostlink.h` and `companion/src/protocol.rs` must match it.

Protocol version: **4**

## Directions

| Direction | Format | Why |
|---|---|---|
| Mac to Dial | Binary frames | Carries JPEG data and other binary payloads |
| Dial to Mac | Text lines ending in `\n` | Shares the port with the firmware log, and stays readable in any serial monitor |

## Mac to Dial: frames

All multi-byte numbers are little-endian.

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 2 | Magic | `D` `K` (0x44 0x4B) |
| 2 | 1 | Version | 4 |
| 3 | 1 | Type | See message types |
| 4 | 4 | Length | Payload size in bytes, 0 to 40960 |
| 8 | Length | Payload | Depends on the type |
| 8 + Length | 4 | CRC | CRC-32 of bytes 2 to 8 + Length - 1 (version, type, length, payload) |

The CRC is the standard CRC-32 (zlib, PNG; check value 0xCBF43926 for the
ASCII string `123456789`).

### Message types

| Type | Name | Payload | Reply |
|---|---|---|---|
| 0x01 | HELLO | None | `@HELLO` |
| 0x02 | ART | One baseline JPEG, 240 x 240 pixels. Empty means the track has no artwork | `@ACK` |
| 0x03 | TRACK | See below | `@ACK` |
| 0x04 | VOLUME | See below | `@ACK` |
| 0x05 | IDLE | Nothing is playing. Empty, or the clock text. See below | `@ACK` |
| 0x06 | SETTINGS | See below | `@ACK` |
| 0x07 | ACCENT | Ring colour. See below | `@ACK` |
| 0x08 | LABEL | Title and artist as a picture. See below | `@ACK` |
| 0x09 | SCREENSHOT | One scene byte. See below | `@EVT shot` lines, then `@ACK` |

The JPEG must be baseline, not progressive. The Dial's decoder cannot read
progressive files.

### TRACK payload

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | Flags. Bit 0: playing. Bit 1: duration is known. Bit 2: a LABEL frame follows |
| 1 | 4 | Duration in ms (0 if unknown) |
| 5 | 4 | Position in ms at the moment of sending |
| 9 | 1 | Title length T in bytes, 0 to 96 |
| 10 | T | Title, UTF-8 |
| 10 + T | 1 | Artist length A in bytes, 0 to 96 |
| 11 + T | A | Artist, UTF-8 |

The Dial advances the position itself while the track is playing. The Mac
sends TRACK again when the track, the playing state or the position (a seek)
changes, and at least every 2 s.

When bit 2 is set, the Dial holds back the title and artist for up to 0.6 s
and waits for a LABEL frame to show in their place. If none arrives it draws
the text from this payload with its built-in font. The built-in font covers
Latin, Greek, Cyrillic and Japanese.

### LABEL payload

The title and artist, drawn by the Mac so that any script can be shown.

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | Width W in pixels, 1 to 176 |
| 1 | 1 | Height H in pixels, 1 to 48 |
| 2 | W x H | Opacity, one byte per pixel, row by row. 0 is clear, 255 is solid |

The Dial blends the picture over the album art as white text, centred
horizontally, with its top edge at screen row 160. The companion always sends
176 x 48: the title in the top 24 rows and the artist in the bottom 24. An
empty payload removes the picture. A new TRACK with a different title or
artist also removes it.

### ACCENT payload

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | Red, 0 to 255 |
| 1 | 1 | Green |
| 2 | 1 | Blue |

The colour of the progress ring and the volume arc. An empty payload returns
to the built-in colour, #7C83FF. The Mac sends ACCENT after every ART.

### IDLE payload

Either empty, or three strings, each as one length byte followed by that many
bytes of UTF-8:

| Order | Field | Example |
|---|---|---|
| 1 | Time | `20:21` or `8:21` |
| 2 | Suffix, shown small after the time | `PM`, or empty |
| 3 | Date | `Sun 6 Dec` |

With the strings the Dial shows a clock. With an empty payload it shows
"Nothing playing". The Dial has no clock of its own. It shows the text it was
last given, so the Mac sends IDLE again when the minute changes.

### VOLUME payload

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | Output volume, 0 to 100. 255 means unknown (the output has no software volume) |
| 1 | 1 | Flags. Bit 0: muted |

### SETTINGS payload

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | Screen brightness, 0 to 255. The Dial treats anything below 8 as 8 |
| 1 | 1 | Beep volume, 0 to 255. 0 turns beeps off |
| 2 | 1 | Flags. Bit 0: show the title and artist over the album art. Bit 1: art motion (drift while playing, lean towards a touch) |
| 3 | 2 | Screen-off time in seconds. 0 means never |

The Mac sends SETTINGS after HELLO on every connection, and again whenever a
setting changes. The Dial keeps nothing across a restart. Until SETTINGS
arrives it uses its built-in defaults: brightness 100, beep volume 48, title
shown, art motion on, screen off after 300 s.

The screen-off time counts from the last knob turn, press or touch, while
nothing is playing. Separately from this setting, the Dial turns its screen
off 3 s after the Mac goes to sleep (USB suspend).

### SCREENSHOT payload

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | Scene. 0: whatever is showing now. 1: the volume overlay. 2: the skip-next overlay. 3: the scrub mode screen. 4: the "Controls only" screen |

An empty payload means scene 0. Scenes 1 to 4 are drawn for the picture only.
The screen itself does not change.

The Dial answers with the frame as 115200 bytes: 240 rows of 240 pixels, each
pixel two bytes, high byte first, in RGB565 (5 bits red, 6 green, 5 blue).
The bytes are sent as base64 text, 39 bytes (52 characters) to a line:

```
@EVT shot AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA
```

About 2950 such lines are followed by `@ACK type=9 ok=1`. `ok=0` means a line
could not be sent in time and the picture is incomplete. The whole exchange
takes about 1.5 s, and the Dial does nothing else meanwhile. The Mac should
allow a longer reply timeout for this frame than for the others.

## Dial to Mac: lines

A line that starts with `@` belongs to the protocol. Any other line is
firmware log output (for example `[SYS] up=15s ...`) and can be shown or
ignored.

| Line | Kind | Meaning |
|---|---|---|
| `@HELLO proto=4 max=40960 fw=0.6.0` | Reply | Answer to HELLO. `proto` is the protocol version, `max` the largest payload accepted |
| `@ACK type=2 ok=1 bytes=5321 ms=48` | Reply | Frame received with a good CRC and handled. `ok=0` means it arrived intact but could not be used (a JPEG that did not decode, a malformed payload). `ms` is the handling time |
| `@NAK reason=<why>` | Reply | Frame dropped. Reasons: `crc`, `length` (over the maximum), `version`, `timeout` (frame stalled for 1 s), `type` (unknown type) |
| `@EVT vol` | Event | The knob was turned. The Mac should read its volume and send VOLUME |
| `@EVT seek -15` | Event | The knob was turned in scrub mode. The Mac should move playback by this many seconds, which can be negative. Several clicks arrive as one event |
| `@EVT shot <base64>` | Event | Part of a screenshot. See SCREENSHOT |

Every line is at most 63 bytes including the newline, so that it fits the
Dial's USB buffer in one piece. If the Mac is not draining the port, the Dial
drops lines. It never waits.

Fields are `key=value` pairs separated by spaces. New fields may be added, so
readers must ignore keys they do not know.

Events are not replies. They can arrive at any time, including while the Mac
is waiting for a reply, and must not be mistaken for one.

## Rules

1. **One frame at a time.** After sending a frame, the Mac waits for a reply
   line before sending the next. The Dial cannot read serial data while it
   decodes a JPEG, and its receive buffer is 16 KB.
2. **Reply timeout is 3 s.** With no reply, the Mac may send again.
   SCREENSHOT is the exception: allow 30 s.
3. **Pace large frames.** The companion writes 1 KB at a time with a 2 ms
   pause.
4. **Resync on magic.** After any error the Dial discards bytes until it sees
   `D` `K` again.
5. **Version check first.** The Mac sends HELLO when it connects and stops if
   `proto` is not the version it was built for.
6. **Keepalive.** The Mac sends TRACK or IDLE at least every 2 s. With no
   valid frame other than HELLO for 6 s, the Dial shows its "Controls only"
   screen.
7. **Never open the port at 1200 baud.** The firmware treats that as a request
   to restart into the bootloader (PlatformIO uses it for uploads). Any other
   baud rate is ignored.
8. **Set DTR when opening the port.** The firmware only writes while DTR is
   set.
9. **One program at a time.** The companion and a serial monitor cannot share
   the port, and the companion must be stopped before flashing.

## Order of frames for a new track

The companion sends these in turn, waiting for each reply:

1. TRACK, with bit 2 set
2. LABEL
3. ART (empty if the track has no artwork)
4. ACCENT (empty if no colour could be taken from the artwork)

The title appears first, since TRACK and LABEL are small. The artwork follows
when it has been fetched and encoded.

## Version history

| Version | Change |
|---|---|
| 1 | HELLO, ART |
| 2 | TRACK, VOLUME, IDLE, `@EVT vol` |
| 3 | SETTINGS |
| 4 | ACCENT, LABEL, SCREENSHOT, clock text in IDLE, TRACK flag bit 2, `@EVT seek`, `@EVT shot` |

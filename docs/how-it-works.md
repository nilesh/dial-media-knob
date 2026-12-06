# How it works

## Overview

```mermaid
flowchart LR
    subgraph Mac
        P[Music app] --> NP[macOS now-playing state]
        NP --> A[Menu bar app]
        V[Output volume] --> A
        K[Media key handling] --> P
        K --> V
    end
    subgraph Dial
        H[USB HID: media keys]
        S[USB serial port]
        UI[Screen]
        S --> UI
    end
    A -- "frames: art, track, volume, settings" --> S
    S -- "lines: replies, events, log" --> A
    H -- "volume, play/pause, next, previous" --> K
```

One USB cable carries two things. The Dial is a composite USB device with a
HID interface and a serial (CDC) interface.

- **Control goes through HID.** A knob click sends a standard "volume up" key,
  exactly as a keyboard would. macOS handles it. No software is needed on the
  Mac for this part.
- **Display goes through serial.** The Mac app pushes what to show. The Dial
  never asks the Mac what is playing.

The one control that does not go through HID is scrubbing. There is no media
key for "jump 5 seconds", so the Dial reports scrub clicks to the app over
serial, and the app asks macOS to seek.

## Firmware

Arduino framework on an ESP32-S3, with M5Unified, M5GFX and the M5Dial
wrapper for the encoder and touch.

### USB

The Arduino core's TinyUSB stack runs with `ARDUINO_USB_MODE=0` (the chip's
own USB stack, not the fixed-function serial/JTAG unit) and
`ARDUINO_USB_CDC_ON_BOOT=1`. With those flags the core starts USB before
`setup()` runs, so the HID objects are globals and register themselves before
that happens.

Media keys go out as HID consumer-control reports. Each key is held for 12 ms
and released, through a small queue, so a fast spin of the knob does not lose
clicks or block the loop.

### Input

| Input | Handling |
|---|---|
| Knob | The encoder gives 4 counts per felt click. Counts are added up and each full click sends one volume key. A part-click left over for 400 ms is thrown away |
| Click | A press and release under a second, with no knob turn during it. The firmware then waits 350 ms. If the button goes down again in that time it is a double click. If not, play/pause is sent |
| Double click | Switches scrub mode on or off, at the moment the second press goes down. Scrub mode needs a track with a known length on screen. It ends after 30 s without a turn or a click, and 2.5 s after there stops being a track to scrub |
| Knob in scrub mode | Each click moves the shown position by 5 s at once. The clicks are added up and reported to the Mac every 120 ms as one `@EVT seek` line, so a fast spin becomes a few seeks and not dozens. For 1.2 s after a click the Dial keeps its own position and ignores the one the Mac reports, which may not have caught up yet |
| Touch | A touch counts as a tap if it lasts under 400 ms and moves under 30 pixels. Its starting x picks the zone: left third previous, right third next, centre play/pause. Touches within 350 ms of a button event or 300 ms of a knob turn are ignored, because pressing or gripping the knob brushes the screen |

### Drawing

The chip has no PSRAM, so a full-screen frame buffer for composing is not
affordable alongside the album art. The screen is drawn in strips instead.

- The decoded album art is kept in one 240 x 240 sprite in 16-bit colour
  (115 KB).
- A second sprite of 240 x 40 pixels (19 KB) is the working strip.
- For each of six strips, the firmware copies the art into the strip at its
  current offset, darkens the parts that sit behind text or an overlay, draws
  the text, ring and icons on top, and pushes the strip to the screen.

A full frame takes about 15 ms. Frames are drawn only when something changed,
at most 30 per second.

M5GFX pushes pixels to the screen with a background DMA transfer. The strip
buffer is reused for the next strip, so the firmware waits for each transfer
to finish (`waitDMA`) before touching the buffer again. Without that wait the
screen shows torn, garbled strips.

**Darkening and blending.** Sprite pixels are RGB565 with the two bytes
swapped. To scale all three colours with one multiplication, a pixel is
spread into a 32-bit number with green moved up out of the way (mask
`0x07E0F81F`), multiplied, and packed back. The same trick blends two pixels
for the sub-pixel art movement and blends the title picture over the art.

**Art motion.** The art's offset is kept in quarter pixels. Two slow sine
waves with different periods (23 s and 31 s) move it up to 6 pixels each way
while a track plays. A finger on the screen adds a lean of up to 10 pixels
towards the touch. The offset eases towards its target each step. A
quarter-pixel position is drawn by blending each pixel with its neighbour, so
the art glides instead of stepping. Where the art slides away from an edge,
the edge pixels repeat.

**Title and artist.** The Dial's built-in fonts cover Latin, Greek, Cyrillic
and Japanese. For everything else, and for better-looking Latin, the Mac draws
the two lines with its own fonts and sends a 176 x 48 picture that holds only
opacity. The Dial blends it over the darkened art as white text. If the
picture has not arrived 0.6 s after the track details, the Dial draws the text
with its built-in font instead, so there is always a title.

**The ring.** Progress is an arc from 12 o'clock. The Mac sends the position
and length with each track update, and the Dial advances the position itself
between updates, so the ring moves smoothly without a stream of messages. Its
colour arrives separately, after the art.

### Receiving frames

`hostlink` reads the serial port byte by byte through a small state machine:
magic, header, payload, CRC. A frame with a bad CRC, an unknown version, or a
length over 40 KB is dropped with a `@NAK` line. A frame that stalls for a
second is abandoned. After any error the receiver looks for the magic bytes
again.

The payload buffer is 40 KB and the serial receive queue is 16 KB. The Mac
sends one frame at a time and waits for the reply, because the Dial does not
read the port while it decodes a JPEG.

### Never blocking on serial

The Arduino core's `Serial.write` waits forever when the USB buffer is full
and the host has stopped reading. That would freeze the knob. All firmware
output therefore goes through `out::line`, which sends a line only if it fits
in the USB buffer right now or within 10 ms, and otherwise drops it and counts
the drop. Lines are kept under 64 bytes so each fits the buffer whole.

### Recovering from a stuck link

- A watchdog restarts the chip if the main loop stops for 5 seconds.
- If the serial endpoint or the HID endpoint stays stuck for 8 seconds while
  the Mac is awake, the firmware restarts itself. The app reconnects on its
  own within a couple of seconds.
- A few counters live in memory that survives a restart (but not a power
  cut): how many boots, how far start-up got, and why the firmware last
  restarted itself. They are printed on the `[DIAG]` line at each connection.

### Screen power

The backlight turns off 3 seconds after the Mac suspends the USB bus (sleep),
and after the idle time from the settings when nothing is playing and nothing
has been touched. Any input wakes it, and so does playback starting.

### Memory

| Use | Size |
|---|---|
| Album art sprite | 115 KB |
| Frame payload buffer | 40 KB |
| Working strip | 19 KB |
| Serial receive queue | 16 KB |
| Title picture | 8 KB |

About 135 KB of heap stays free in normal running.

## Mac app

One Rust binary. With no arguments it runs as the menu bar app. With a command
it runs as a command-line tool.

### Threads

- The **main thread** runs the menu bar: a `tao` event loop with the
  accessory activation policy (no Dock icon) and a `tray-icon` menu.
- The **engine thread** owns the serial port. It finds the Dial, keeps it up
  to date, and reports status back to the menu.

Settings are shared between the two behind a mutex. The engine compares them
with what the Dial last received on every pass and sends a SETTINGS frame when
they differ.

### The engine loop

Four times a second the engine:

1. reads the now-playing state,
2. sends TRACK if the track, play state or position changed, or if 2 seconds
   have passed (the keepalive),
3. on a new track, draws and sends the title picture, then fetches, resizes
   and sends the artwork, then the ring colour,
4. sends IDLE with the clock text when nothing is playing, and again when the
   minute changes.

Between passes it reads lines from the Dial. `@EVT vol` makes it read the
Mac's volume shortly afterwards (twice, at 80 ms and 350 ms, because macOS
applies a key press with a short delay) and send VOLUME. `@EVT seek` makes it
seek. The new position is the reported one plus the seconds asked for. If
another seek went out less than a second earlier, it starts from that seek's
target instead, because the reported position can lag behind and quick turns
would otherwise lose steps.

If the port disappears, the engine drops the connection and looks for the Dial
again every 2 seconds. Unplugging, replugging, flashing and Mac sleep all
recover without touching the app.

### Now playing

macOS has no public API for "what is any app playing". The app uses the
`media-remote` crate, which reaches the private MediaRemote framework by
running a small script under `/usr/bin/perl`, a system binary that is still
allowed to use it. This gives the title, artist, length, position, play
state and artwork for whichever app macOS treats as the current player, and
it accepts seek commands. `nowplaying.rs` is the only file that knows about
this, so a different source can replace it.

### Artwork

The artwork is cropped to a square, resized to 240 x 240 and encoded as a
baseline JPEG. Quality starts at 85 and steps down until the file fits in
40 KB. Typical covers come to 10 to 25 KB and take about 0.2 s to send and
decode.

The ring colour comes from the same resized image. Pixels are sorted into 24
hue buckets, weighted by how saturated they are. The heaviest bucket wins, and
its average hue is turned into a colour at a fixed lightness so it always
stands out against the dark ring track. Artwork with almost no colour gives no
ring colour, and the Dial uses its built-in one.

### Title picture

`text.rs` uses `cosmic-text` with the system's fonts. It shapes each line
properly (joined letters, right-to-left scripts, combining marks), cuts lines
that are too long with an ellipsis, and centres them by where the glyphs
actually sit. The title is 17 px bold with up to 168 pixels of width. The
artist is 14 px with up to 142 pixels, because the round screen is narrower
lower down.

### Volume

Read with `osascript -e 'get volume settings'`. The Dial changes the volume
with HID keys and the app only reads the result, so the two cannot disagree
about who is in charge.

### One copy at a time

A lock file stops a second copy from starting. Two copies would fight over the
serial port.

## Versions

The firmware and the app each carry the protocol version. The app checks it
when it connects and refuses to talk to a Dial with a different one. Build
both from the same commit.

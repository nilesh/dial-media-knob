# Dial Media Knob

A USB media knob for the Mac, built on the [M5Stack Dial](https://docs.m5stack.com/en/core/M5Dial) (K130).
Turn it for volume, press it to play or pause, tap the screen to skip, and
double-click to turn the knob into a scrub wheel. The round screen shows the album art
of whatever the Mac is playing.

<p align="center">
  <img src="docs/images/photos/dial-now-playing.jpg" width="200" alt="The Dial showing the track that is playing">
  <img src="docs/images/photos/dial-volume.jpg" width="200" alt="The Dial showing the volume">
  <img src="docs/images/photos/dial-scrub.jpg" width="200" alt="The Dial in scrub mode">
  <img src="docs/images/photos/dial-paused.jpg" width="200" alt="The Dial showing a paused track">
</p>
<p align="center"><sub>The Dial running this firmware: now playing, volume, scrub mode and paused.</sub></p>

The [Dial](https://docs.m5stack.com/en/core/M5Dial) is a palm-sized knob with
a 1.28 inch round touchscreen in the middle. The outer ring turns, and the
whole face presses down as a button.

There are two parts in this repository:

- **Firmware** for the Dial (PlatformIO, Arduino framework, C++). The Dial
  appears to the Mac as one USB device with two functions: a media-key
  keyboard and a serial port.
- **A menu bar app** for the Mac, written in Rust. It reads what is playing
  and sends the album art, track details and volume to the Dial over the
  serial port.

The controls work without the app, on any computer that accepts USB media
keys. The app adds everything on the screen.

The photos on this page are of the real device. The album covers visible in
them belong to their owners. The pictures in the [Screens](#screens) section
were read back from the Dial's own screen buffer over USB (see
[Taking screenshots](docs/building.md#taking-screenshots)), with a made-up
track and test image. The dark rim around those is drawn by the tool to
suggest the knob.

## Controls

| Action | Result |
|---|---|
| Turn the knob | Volume up or down, one step per click |
| Click the knob | Play or pause |
| Double-click the knob | Scrub mode on or off |
| Turn the knob in scrub mode | Move through the track, 5 seconds per click |
| Tap the centre of the screen | Play or pause |
| Tap the left third | Previous track |
| Tap the right third | Next track |

Each accepted action gives a short beep. Touches during a knob turn or a
press are ignored, so a hand on the knob does not skip tracks.

<p align="center">
  <img src="docs/images/photos/dial-skip-previous.jpg" width="250" alt="The Dial after a tap on the left: previous track">
  <img src="docs/images/photos/dial-skip-next.jpg" width="250" alt="The Dial after a tap on the right: next track">
</p>
<p align="center"><sub>A tap on the left or right third skips a track. The arrow shows for half a second.</sub></p>

**Scrub mode.** A double click switches the knob from volume to scrubbing.
The screen shows the position for as long as the mode is on, and two rising
tones mark the switch. A second double click goes back to volume, with two
falling tones. The mode also ends by itself after 30 seconds without a turn
or a click. Clicks and taps work as usual while it is on. If there is nothing
to scrub (nothing playing, a live stream, or the Mac app not running), a
double click gives one low tone and changes nothing.

A single click acts about a third of a second after the knob comes back up.
The Dial waits that long to see whether a second click follows. A tap on the
centre of the screen plays or pauses without the wait.

## Screens

<table>
  <tr>
    <td align="center"><img src="docs/images/now-playing.png" width="200" alt=""><br><b>Now playing</b><br>Album art, progress ring, title and artist</td>
    <td align="center"><img src="docs/images/art-only.png" width="200" alt=""><br><b>Art only</b><br>With "Show Title and Artist" off</td>
    <td align="center"><img src="docs/images/paused.png" width="200" alt=""><br><b>Paused</b><br>Dimmed art and a pause mark</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/volume.png" width="200" alt=""><br><b>Volume</b><br>The Mac's real volume, for 1.5 s after a turn</td>
    <td align="center"><img src="docs/images/scrub.png" width="200" alt=""><br><b>Scrub</b><br>The position, while scrub mode is on</td>
    <td align="center"><img src="docs/images/skip.png" width="200" alt=""><br><b>Skip</b><br>An arrow on the tapped side, for 0.5 s</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/clock.png" width="200" alt=""><br><b>Clock</b><br>When nothing is playing</td>
    <td align="center"><img src="docs/images/nothing-playing.png" width="200" alt=""><br><b>Nothing playing</b><br>The same, with the clock setting off</td>
    <td align="center"><img src="docs/images/controls-only.png" width="200" alt=""><br><b>Controls only</b><br>The Mac app is not running</td>
  </tr>
</table>

Details that do not show in a still picture:

- **The ring takes its colour from the album art.** The app picks the most
  prominent vivid hue in the artwork and lightens it so it reads against the
  dark track. Black and white artwork keeps the built-in violet-blue.
- **The art moves a little.** It drifts slowly while a track plays and leans
  towards a finger resting on the screen. The text and the ring stay still.
  The movement is in quarter-pixel steps, so it looks smooth. This can be
  switched off.
- **Titles work in any script.** The Mac draws the title and artist with its
  own fonts and sends them as a small picture, so Devanagari, Arabic, Chinese
  and the rest show correctly. Long titles end in an ellipsis.
- **The screen turns off** after a set idle time, and a few seconds after the
  Mac goes to sleep. Any turn, press or touch wakes it. So does playback
  starting.

## What you need

| | |
|---|---|
| Hardware | M5Stack Dial (K130) and a USB-C data cable. No other parts and no wiring |
| Mac | Built and tested on macOS 15.8, Apple silicon. Intel Macs are untested |
| For the firmware | [PlatformIO Core](https://docs.platformio.org/en/latest/core/installation/index.html) |
| For the app | [Rust](https://rustup.rs) (stable) |

The Dial has no battery in this build. It runs only while plugged in.

## Quick start

Flash the Dial:

```
cd firmware
pio run -t upload
```

The first time the Dial shows up with its new USB name, macOS asks "Allow
accessory to connect?". Click Allow. The knob, press and taps work from this
point.

Build and start the Mac app:

```
cd companion
./scripts/build-app.sh
open ~/Applications/"Dial Media Knob.app"
```

A knob icon appears in the menu bar and the Dial starts showing what is
playing. Full steps, the command-line tools and troubleshooting are in
[docs/building.md](docs/building.md).

## The menu bar app

The app has no Dock icon. Its menu shows whether the Dial is connected and
what is playing, and holds the settings:

<p align="center">
  <img src="docs/images/menu-bar-app.png" width="315" alt="The app's menu, open from its knob icon in the menu bar">
</p>

| Setting | Choices | Default |
|---|---|---|
| Brightness | Low, Medium, High | Medium |
| Beeps | Off, Soft, Loud | Soft |
| Screen Off When Idle | Never, or after 1, 5 or 15 minutes | 5 minutes |
| Clock When Idle | Off, 12-Hour, 24-Hour | 24-Hour |
| Show Title and Artist | On or off | On |
| Art Motion | On or off | On |
| Launch at Login | On or off | Off |

A change reaches the Dial within a quarter of a second. Settings are saved in
`~/Library/Application Support/Dial Media Knob/config.toml`. The Dial stores
nothing itself.

The menu also has **Open Log** (`~/Library/Logs/Dial Media Knob.log`) and
**Quit**.

## Repository layout

```
firmware/                 PlatformIO project for the Dial
  platformio.ini          Board, pinned platform and library versions, USB flags
  src/main.cpp            Knob, button, touch, beeps, USB keys, message handling
  src/ui.cpp, ui.h        Everything drawn on the screen
  src/hostlink.cpp, .h    Receives and checks frames from the Mac
  src/out.cpp, out.h      Serial output that never blocks
companion/                Rust program for the Mac
  src/main.rs             Command line. With no command it runs as the app
  src/app.rs              Menu bar icon and menu
  src/engine.rs           Keeps the Dial in step with what is playing
  src/nowplaying.rs       Reads the Mac's now-playing state
  src/art.rs              Resizes and encodes artwork, picks the ring colour
  src/text.rs             Draws the title and artist with the Mac's fonts
  src/protocol.rs         Builds frames for the Dial
  src/dial.rs             Finds the Dial and talks to its serial port
  src/shots.rs            Screenshots of the Dial's screen
  scripts/build-app.sh    Builds, wraps and installs the .app
docs/
  building.md             Build, flash, install, tools, troubleshooting
  how-it-works.md         Design of both halves
  protocol.md             The serial protocol between them
  images/                 Screenshots
```

## Documentation

- [Building, installing and troubleshooting](docs/building.md)
- [How it works](docs/how-it-works.md)
- [Serial protocol](docs/protocol.md)

## Known limits

- **macOS only for the app.** The firmware's controls work on any host. The
  app's now-playing reader is Mac specific.
- **The now-playing reader uses a private Apple framework**, reached through
  the `media-remote` crate and `/usr/bin/perl`. It works on macOS 15.8. A
  macOS update could break it. Only `companion/src/nowplaying.rs` depends on
  it.
- **Media keys go to whichever app macOS treats as the current media app**,
  like the keyboard's own media keys.
- **Scrubbing needs an app that accepts seek commands** and a track with a
  known length. Live streams do not scrub.
- **The buzzer is a piezo**, so beeps are short and thin. They sound even when
  the Mac is muted.
- **The round screen crops the corners** of square album art.
- **The volume number needs the app.** Without it the overlay shows only + or -.
- **The app is signed ad hoc for the Mac that built it.** It is not notarised,
  so build it on the Mac that will run it.
- **No battery.** The Dial has a battery connector, but this build does not
  use sleep modes and has not been tested on battery.

## License

[MIT](LICENSE).

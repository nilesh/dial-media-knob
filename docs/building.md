# Building, installing and troubleshooting

## Contents

- [Hardware](#hardware)
- [Firmware](#firmware)
- [Mac app](#mac-app)
- [Command-line tools](#command-line-tools)
- [Taking screenshots](#taking-screenshots)
- [Files the app uses](#files-the-app-uses)
- [Removing everything](#removing-everything)
- [Troubleshooting](#troubleshooting)

## Hardware

One M5Stack Dial (K130) and a USB-C data cable. Nothing is wired up.
Everything used is on the board:

| Function | Part | Pins |
|---|---|---|
| Knob | Rotary encoder | A G41, B G40 |
| Press | Button under the screen | G42 |
| Touch | FT3267, I2C address 0x38 | SDA G11, SCL G12, INT G14 |
| Screen | GC9A01, 240 x 240, round | G4 to G9 |
| Beeps | Piezo buzzer | G3 |
| USB | Native USB of the ESP32-S3 | D- G19, D+ G20 |

The chip is an ESP32-S3 (StampS3 module) with 8 MB flash and no PSRAM. Power
comes from the Mac over USB.

## Firmware

### Tools

[PlatformIO Core](https://docs.platformio.org/en/latest/core/installation/index.html),
or the PlatformIO extension in VS Code. The platform and every library version
are pinned in `firmware/platformio.ini`:

| Package | Version |
|---|---|
| espressif32 platform | 6.12.0 |
| M5Dial | 1.0.3 |
| M5Unified | 0.3.1 |
| M5GFX | 0.3.1 |

The board ID is `m5stack-stamps3`. The Dial is a StampS3 on a carrier board,
and M5Stack's documentation page for the Dial does not give a PlatformIO
block of its own.

### Build and flash

Quit the Mac app first if it is running. It holds the serial port.

```
cd firmware
pio run -t upload
```

The first build downloads the toolchain and takes a few minutes. Later builds
take seconds.

No download mode is needed for a normal upload. PlatformIO opens the serial
port at 1200 baud, the firmware takes that as a request to restart into the
bootloader, and the upload continues from there.

### If an upload cannot connect

Put the Dial into download mode by hand:

1. Unplug the USB cable.
2. Hold the **G0** button on the orange StampS3 module (on the back, reached
   through the hole in the case).
3. Plug the cable in while holding the button, then release it.
4. Run `pio run -t upload` again.
5. Unplug and replug the Dial when the upload finishes.

### The macOS accessory prompt

The first time the firmware runs, the Dial's USB name changes to "Dial Media
Knob" and macOS asks **"Allow accessory to connect?"**. Click **Allow**. If
the prompt is dismissed, the Mac ignores the Dial. Unplug it and plug it in
again to get the prompt back.

### Check it without the app

- Turn the knob: the Mac's volume changes and the volume overlay shows + or -.
- Click: music plays or pauses.
- Tap left or right: previous or next track.
- The screen shows "Controls only".

### Constants worth knowing

These are at the top of `firmware/src/main.cpp`:

| Constant | Value | Meaning |
|---|---|---|
| `COUNTS_PER_CLICK` | 4 | Encoder counts per felt click |
| `CLOCKWISE_SIGN` | 1 | Set to -1 if clockwise lowers the volume |
| `DOUBLE_CLICK_MS` | 350 | Longest gap between the two clicks of a double click. A single click waits this long before it acts |
| `SCRUB_TIMEOUT_MS` | 30000 | Scrub mode ends after this long without a turn or a click |
| `SEEK_SECONDS_PER_CLICK` | 5 | Scrub distance per click |
| `TAP_MAX_MS` | 400 | A touch held longer is not a tap |
| `ZONE_PREVIOUS_MAX_X`, `ZONE_NEXT_MIN_X` | 79, 160 | Edges of the three tap zones |
| `PRESS_MAX_MS` | 1000 | A press held longer is not a click |

There are no Wi-Fi credentials, tokens or other secrets anywhere in this
project. The Dial's radios are not used.

## Mac app

### Tools

[Rust](https://rustup.rs), stable. Crate versions are pinned exactly in
`companion/Cargo.toml`.

### Build and install

```
cd companion
./scripts/build-app.sh
open ~/Applications/"Dial Media Knob.app"
```

The script:

1. builds the release binary,
2. wraps it as `Dial Media Knob.app` with an `Info.plist` that keeps it out of
   the Dock,
3. signs it ad hoc for this Mac,
4. stops any running copy, and
5. installs it to `~/Applications`.

The app is not notarised. Build it on the Mac that will run it. An app copied
from another Mac will be stopped by Gatekeeper.

### Launch at login

Switch on **Launch at Login** in the menu. This writes
`~/Library/LaunchAgents/com.github.nilesh.dial-media-knob.plist`, which takes
effect at the next login. The file stores the app's path, so if the app is
moved, switch the setting off and on again.

### Permissions

The app asks for none. It needs no Accessibility, Automation or Bluetooth
access. It reads the now-playing state through `/usr/bin/perl` and the volume
through `/usr/bin/osascript`, both of which ship with macOS.

## Command-line tools

The same binary has commands for testing. Quit the menu bar app first, since
only one program can hold the Dial's serial port.

```
cd companion
B=./target/release/dial-companion

$B run                       # like the app, logging to the terminal
$B now                       # print what the Mac reports as playing (no Dial needed)
$B hello                     # check the link and print the firmware version
$B test                      # show the built-in test image with a made-up track
$B send cover.png            # show any JPEG or PNG
$B monitor                   # print the Dial's log until Ctrl-C
$B screenshot shot.png       # save a picture of what the Dial is showing
$B screenshots docs/images   # save pictures of every screen
$B label "Title" "Artist" label.png   # save the title picture (no Dial needed)
```

`--port /dev/cu.usbmodemXXXX` before the command picks a port by hand. Without
it the program looks for the USB device named "Dial Media Knob".

Run the unit tests with `cargo test`.

## Taking screenshots

The Dial can send back its own screen. The pictures in this repository were
made this way:

```
cd companion
./target/release/dial-companion screenshots ../docs/images
```

The command puts the built-in test image and a made-up track on the Dial,
then asks for each screen in turn. For screens that normally need a hand on
the controls (volume, scrub, skip) and for "Controls only", the firmware draws the
screen on request without waiting for the real event. Each picture takes
about 1.5 seconds.

What comes back is the exact 240 x 240 frame the firmware composed, in the
screen's own 16-bit colour. The tool doubles it in size and draws a dark rim
around it. The rim is decoration and is not a photograph of the device.

`screenshot <file>` saves whatever is on the screen at that moment, including
real album art.

## Files the app uses

| File | Purpose |
|---|---|
| `~/Applications/Dial Media Knob.app` | The app |
| `~/Library/Application Support/Dial Media Knob/config.toml` | Settings |
| `~/Library/Application Support/Dial Media Knob/instance.lock` | Makes sure only one copy runs |
| `~/Library/Logs/Dial Media Knob.log` | Log, capped at 1 MB with one older file kept |
| `~/Library/LaunchAgents/com.github.nilesh.dial-media-knob.plist` | Only while Launch at Login is on |

The settings file can be edited by hand. Quit the app first.

```toml
brightness = "medium"      # "low", "medium" or "high"
beeps = "soft"             # "off", "soft" or "loud"
screen_off_minutes = 5     # 0 means never
show_title = true
art_motion = true
clock = "24h"              # "off", "12h" or "24h"
```

## Removing everything

1. Switch off **Launch at Login** in the menu, then choose **Quit**.
2. Delete the app, the `Dial Media Knob` folder in
   `~/Library/Application Support`, and the log file.
3. To return the Dial to stock, flash any other firmware onto it. Use the
   download mode steps above if the upload cannot connect.

## Troubleshooting

Start with the log: **Open Log** in the app's menu. Lines that start with
`dial |` come from the firmware.

| Symptom | Likely cause and fix |
|---|---|
| The Mac does not react to the knob at all | The accessory prompt was dismissed. Unplug, plug in again, click Allow. Also check the cable carries data |
| The screen stays on "Controls only" | The app is not running, or another program holds the serial port (a serial monitor, an upload). The menu's first line says whether the Dial is connected |
| The menu says "Dial: not connected" | The Dial is unplugged, or it is running other firmware. The app looks for the USB name "Dial Media Knob" |
| The log says the protocol version does not match | The firmware and the app were built from different versions. Flash the firmware and rebuild the app from the same commit |
| Upload fails with "could not open port" or "port busy" | The app is still running. Quit it and upload again |
| Upload cannot connect | Use download mode, described above |
| Volume overlay shows + or - with no number | The Mac's current output has no software volume (some HDMI and USB audio devices), or the app is not running. The keys are still sent |
| Art is missing for a track | The playing app gave none. The Dial shows a plain dark background with the title |
| Title shows in the Dial's plain font for a moment | The Mac-drawn title arrives a fraction of a second after the track details. If it never arrives, the Dial falls back to its built-in font after 0.6 s |
| A double click gives one low tone | There is nothing to scrub: nothing is playing, the track has no known length (a live stream), or the app is not running |
| Scrub mode shows a new position but playback does not move | The playing app does not accept seek commands. The Dial goes back to the real position after about a second |
| Play/pause feels slightly late | A single click waits 0.35 s for a possible second click. Lower `DOUBLE_CLICK_MS`, or tap the centre of the screen |
| The Dial restarted by itself | The firmware restarts if its USB link stays stuck for 8 s or its main loop stops for 5 s. The next connection logs the reason on the `[DIAG]` line: `why=1` serial stuck, `why=2` media keys stuck, `reset=` the chip's own reset reason |
| Nothing is shown as playing although music is on | macOS did not report a now-playing app. Check with `dial-companion now`. If that prints nothing on a new macOS version, the private framework the reader depends on may have changed |

### Reading the firmware log

| Line | Meaning |
|---|---|
| `[SYS] up=120 heap=135036 keys=9 ok=516 bad=0 drop=0` | Every 10 s. Uptime in seconds, free memory, keys sent, good and bad frames received, log lines dropped |
| `[DIAG] boots=4 reset=0 why=0 stage=2 drop=0` | On each connection. Boot count since power-on and the reason for the last restart |
| `[UI] last frame took 15 ms` | Time to compose and push one full frame |
| `[UI] art=1 band=1 heap=... largest=...` | Whether the two screen buffers were allocated at start |
| `[BTN]`, `[TOUCH]` | Button presses and touches, with the reason a touch was or was not taken as a tap |
| `[SCRUB] on: double click` | Scrub mode switching, with the reason (double click, timeout, nothing to scrub) |
| `[HID]`, `[USB]`, `[SCREEN]` | A key that could not be sent, USB state changes, the screen turning on or off |

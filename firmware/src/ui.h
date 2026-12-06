// Screens for the Dial Media Knob: now playing, paused, volume, scrub, skip,
// nothing playing (with an optional clock) and controls only.
//
// The UI holds the state it is told about and redraws when something changes.
// Nothing here talks to USB.
#pragma once

#include <Arduino.h>

namespace ui {

// Allocates the drawing buffers. Call once, before anything else allocates
// large blocks. Returns false if the album art buffer could not be allocated;
// the UI then runs without art.
bool begin();

// Prints buffer and font details to the serial log. Boot-time log lines are
// lost because nothing is listening yet, so this is called on HELLO.
void logDiagnostics();

// Call for every valid frame from the companion other than HELLO. The
// "controls only" screen shows when none has arrived for a few seconds.
void linkAlive(uint32_t now);

// Decodes a JPEG as the current album art. length 0 means the track has no
// art. Returns false if the JPEG could not be decoded.
bool setArt(const uint8_t* jpeg, size_t length);

// The colour of the progress ring and volume arc. `fromArt` false goes back
// to the built-in colour.
void setAccent(bool fromArt, uint8_t red, uint8_t green, uint8_t blue);

// `labelFollows` means the companion is about to send the title and artist as
// a picture (setLabel), so the built-in font should not be drawn meanwhile.
void setTrack(const String& title, const String& artist, bool playing, bool hasDuration,
              uint32_t durationMs, uint32_t elapsedMs, bool labelFollows, uint32_t now);

// The title and artist, drawn on the Mac so that any script displays. The
// payload is a width byte, a height byte, then one opacity byte per pixel.
// length 0 removes the label. Returns false if the payload is malformed.
bool setLabel(const uint8_t* payload, size_t length);

// Nothing is playing on the Mac. With a non-empty `time` the screen shows a
// clock: for example "8:21", "PM", "Sun 6 Dec".
void setIdle(const String& time, const String& suffix, const String& date);

// The Mac's real volume, 0 to 100. A negative value means unknown.
void setVolume(int percent, bool muted);

// One knob click. direction is +1 (up) or -1 (down). Shows the volume overlay.
void knobTurned(int direction, uint32_t now);

// True when a track with a known length is on screen, so seeking makes sense.
bool canSeek(uint32_t now);

// One knob click in scrub mode. Moves the shown position at once. The
// companion does the real seek.
void seekBy(int seconds, uint32_t now);

// Scrub mode: the knob moves through the track, and the screen shows the
// position for as long as the mode is on.
void setScrubMode(bool on);

// An accepted skip tap. direction is +1 (next) or -1 (previous).
void skipTapped(int direction, uint32_t now);

// Whether the now-playing screen shows the title and artist over the art.
void setShowTitle(bool show);

// Art motion: the album art drifts slowly while a track plays, and leans
// towards a finger resting on the screen. The text and ring stay put.
void setArtMotion(bool enabled);

// Call every loop with the touch panel's state. x and y are only used while
// touching is true.
void setTouch(bool touching, int x, int y);

// True while the now-playing screen is up and the track is playing.
bool isPlaying(uint32_t now);

// The backlight is controlled elsewhere. While the screen is off the UI skips
// drawing, and it redraws everything when the screen comes back on.
void setScreenOn(bool on);

// Call every loop. Handles timeouts, motion and the progress ring, and redraws
// when needed.
void tick(uint32_t now);

// Screenshots, for documentation and for checking the screens from the Mac.
// Scenes other than SCENE_CURRENT show an overlay or screen that normally
// needs a hand on the controls.
const uint8_t SCENE_CURRENT = 0;
const uint8_t SCENE_VOLUME = 1;
const uint8_t SCENE_SKIP_NEXT = 2;
const uint8_t SCENE_SEEK = 3;
const uint8_t SCENE_CONTROLS_ONLY = 4;

// Composes one frame and hands it to `sink` in pieces, top row first, as
// 16-bit RGB565 pixels with the high byte first. Nothing on the real screen
// changes. Returns false if the sink reports a failure.
bool capture(uint8_t scene, uint32_t now, bool (*sink)(const uint8_t* bytes, size_t length));

}  // namespace ui

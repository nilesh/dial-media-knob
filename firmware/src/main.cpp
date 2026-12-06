// Dial Media Knob: a USB media knob for the Mac on the M5Stack Dial.
//
// Turn the knob for volume. Press the screen, or tap its centre, for
// play/pause. Tap the left third for previous track and the right third for
// next. The keys go to the Mac as USB HID consumer control reports, the same
// thing a keyboard's media keys send.
//
// The Mac companion sends album art, track details and the volume over the
// same USB cable (see hostlink.h and docs/protocol.md). The screens are in
// ui.cpp. Without the companion the controls still work.
//
// Board: M5Stack Dial (K130), ESP32-S3. Pins are handled by the M5Dial library:
//   Encoder A G41, B G40. Front button G42. Touch FT3267 on I2C 0x38
//   (SDA G11, SCL G12, INT G14). LCD GC9A01 on G4 to G9. Buzzer G3.
//   USB D- G19, D+ G20.

#include <Arduino.h>
#include <M5Dial.h>
#include "USB.h"
#include "USBHID.h"
#include "USBHIDConsumerControl.h"
#include "esp32-hal-tinyusb.h"

#include "hostlink.h"
#include "out.h"
#include "ui.h"

#if ARDUINO_USB_MODE != 0 || !ARDUINO_USB_CDC_ON_BOOT
#error "Needs ARDUINO_USB_MODE=0 and ARDUINO_USB_CDC_ON_BOOT=1. See platformio.ini."
#endif

// These two must be globals. Their constructors register the HID interface,
// and the Arduino core starts USB before setup() runs. Declared any later, the
// Mac would see a serial port only.
USBHIDConsumerControl ConsumerControl;
USBHID Hid;

namespace {

const char* const FIRMWARE_NAME = "0.6.0";

const uint32_t STATUS_POLL_MS = 250;
const uint32_t HEARTBEAT_MS = 10000;

// Self-repair. If serial output to the Mac, or the HID endpoint, stays stuck
// for this long while the Mac is awake and connected, the firmware restarts.
// A restart takes about two seconds and the companion reconnects by itself.
const uint32_t USB_STALL_RESTART_MS = 8000;

// Why the firmware last restarted itself. Reported to the companion on HELLO.
const uint32_t WHY_NONE = 0;
const uint32_t WHY_SERIAL_STALLED = 1;
const uint32_t WHY_HID_STALLED = 2;

// These survive a restart (not a power cycle). They record how many times the
// firmware has started, and which part of the main loop was running when it
// last stopped, so that a freeze can be traced after the fact.
const uint32_t RTC_MAGIC = 0xD1A10001;
RTC_NOINIT_ATTR uint32_t rtcMagic;
RTC_NOINIT_ATTR uint32_t rtcBoots;
RTC_NOINIT_ATTR uint32_t rtcStage;
RTC_NOINIT_ATTR uint32_t rtcWhy;
uint32_t previousStage = 0;
uint32_t previousWhy = 0;

// Loop stages, for rtcStage.
enum : uint32_t {
  STAGE_SETUP = 1,
  STAGE_UPDATE = 2,
  STAGE_ENCODER = 3,
  STAGE_BUTTON_TOUCH = 4,
  STAGE_KEYS = 5,
  STAGE_LINK_POLL = 6,
  STAGE_FRAME = 7,
  STAGE_UI = 8,
  STAGE_STATUS = 9,
};

// Settings. The Mac app sends these when it connects and whenever one is
// changed in its menu. The values here apply until then, and whenever the Dial
// is used without the app.
struct Settings {
  uint8_t brightness = 100;         // backlight, 0 to 255
  uint8_t beepVolume = 48;          // 0 is off. Loudness rises with the square of this
  bool showTitle = true;            // title and artist over the album art
  bool artMotion = true;            // the art drifts while playing and leans to a touch
  uint16_t screenOffSeconds = 300;  // screen off after this long idle. 0 is never
};
Settings settings;
const uint8_t MIN_BRIGHTNESS = 8;   // a setting below this would look like a dead screen

// The screen also turns off a few seconds after the Mac goes to sleep.
const uint32_t SLEEP_SCREEN_OFF_MS = 3000;

// Encoder. The Dial's encoder gives 4 counts per click (measured 2026-12-06).
const int COUNTS_PER_CLICK = 4;
const int CLOCKWISE_SIGN = 1;            // set to -1 if clockwise lowers the volume
const uint32_t ENCODER_SETTLE_MS = 400;  // drop a part-click left over after this long

// Screen taps. A tap is a short touch that barely moves, with no button press
// during or just around it and no knob movement just before it. The button
// rule matters: pressing the screen to click the button also touches the
// panel, and without the rule one press would toggle playback twice.
const uint32_t TAP_MAX_MS = 400;
const int TAP_MAX_MOVE_PX = 30;
const uint32_t TAP_BUTTON_GUARD_MS = 350;
const uint32_t TAP_KNOB_GUARD_MS = 300;  // ignore touches while the knob is being turned
const int ZONE_PREVIOUS_MAX_X = 79;      // x 0 to 79: previous track
const int ZONE_NEXT_MIN_X = 160;         // x 160 to 239: next track. Between them: play/pause

// HID keys. A key is a press report, then a release report a moment later.
const uint32_t KEY_HOLD_MS = 12;
const size_t KEY_QUEUE_SIZE = 32;        // extra clicks are dropped when this is full

// The companion re-reads the Mac's volume when it sees "@EVT vol".
const uint32_t VOLUME_EVENT_GAP_MS = 60;

// Button clicks. One click is play/pause. A double click switches the knob
// between volume and scrub mode. To tell them apart, a single click waits
// this long for a second press before it acts.
const uint32_t DOUBLE_CLICK_MS = 350;
// A press held this long is not a click.
const uint32_t PRESS_MAX_MS = 1000;

// Scrub mode: the knob moves through the track. The companion does the seek
// when it sees "@EVT seek <seconds>". The mode ends on a second double click,
// or by itself after this long without a turn or a click.
const uint32_t SCRUB_TIMEOUT_MS = 30000;
// Between two tracks there can be a moment with no known length. Scrub mode
// only ends when that has lasted this long.
const uint32_t SCRUB_NO_TRACK_MS = 2500;
const int SEEK_SECONDS_PER_CLICK = 5;
const uint32_t SEEK_EVENT_GAP_MS = 120;  // clicks within this are sent as one event

// Feedback beeps on the buzzer (G3). Short on purpose. The volume is a setting.
const uint16_t BEEP_TICK_HZ = 3600;     // one knob click
const uint16_t BEEP_TICK_MS = 6;
const uint32_t BEEP_TICK_GAP_MS = 30;   // at most one tick per gap, so fast turns don't buzz
const uint16_t BEEP_PRESS_HZ = 2200;    // front button
const uint16_t BEEP_PRESS_MS = 28;
const uint16_t BEEP_TAP_HZ = 2800;      // accepted screen tap
const uint16_t BEEP_TAP_MS = 28;
const uint16_t BEEP_MODE_LOW_HZ = 2200;   // scrub mode on: low then high. Off: high then low
const uint16_t BEEP_MODE_HIGH_HZ = 3300;
const uint16_t BEEP_MODE_MS = 40;
const uint32_t BEEP_MODE_GAP_MS = 25;     // silence between the two tones
const uint16_t BEEP_REFUSE_HZ = 1200;     // double click with nothing to scrub
const uint16_t BEEP_REFUSE_MS = 70;

bool usbMounted = false;
bool hidReady = false;
long encoderPos = 0;
int encoderRemainder = 0;
uint32_t lastEncoderMoveMs = 0;
bool encoderHasMoved = false;
bool buttonDown = false;
bool pressTurned = false;     // the knob was turned during this press
uint32_t pressStartMs = 0;
bool clickPending = false;    // one click seen, waiting to see whether a second follows
uint32_t clickPendingSinceMs = 0;
bool ignoreRelease = false;   // this press was the second of a double click
bool scrubMode = false;
uint32_t scrubLastUseMs = 0;
uint32_t scrubLastPossibleMs = 0;  // when there was last a track to scrub
uint16_t secondBeepHz = 0;    // the second tone of a two-tone beep, waiting its turn
uint32_t secondBeepAtMs = 0;
int seekPendingSeconds = 0;   // turned but not yet reported to the companion
uint32_t lastSeekEventMs = 0;
uint32_t keysSent = 0;
uint32_t touchDowns = 0;
bool touchSawButton = false;
bool buttonEventSeen = false;
uint32_t lastButtonEventMs = 0;

uint32_t lastPollMs = 0;
uint32_t lastHeartbeatMs = 0;
uint32_t lastTickMs = 0;
uint32_t lastVolumeEventMs = 0;
bool hidStalled = false;
uint32_t hidStalledSinceMs = 0;

bool screenOn = true;
uint32_t lastActivityMs = 0;
bool macAsleep = false;
uint32_t macAsleepSinceMs = 0;

// Key queue: a ring buffer of consumer control usage codes waiting to be sent.
uint16_t keyQueue[KEY_QUEUE_SIZE];
size_t keyHead = 0;
size_t keyCount = 0;
bool keyIsDown = false;
uint32_t keyDownMs = 0;

void beep(uint16_t hz, uint16_t ms) {
  if (settings.beepVolume > 0) {
    M5Dial.Speaker.tone(hz, ms);
  }
}

// Two tones, one after the other. The second starts from serviceBeeps.
void beepPair(uint16_t firstHz, uint16_t thenHz, uint32_t now) {
  beep(firstHz, BEEP_MODE_MS);
  secondBeepHz = thenHz;
  secondBeepAtMs = now + BEEP_MODE_MS + BEEP_MODE_GAP_MS;
}

void serviceBeeps(uint32_t now) {
  if (secondBeepHz != 0 && static_cast<int32_t>(now - secondBeepAtMs) >= 0) {
    beep(secondBeepHz, BEEP_MODE_MS);
    secondBeepHz = 0;
  }
}

void setScrub(bool on, uint32_t now, const char* why) {
  if (on == scrubMode) {
    return;
  }
  scrubMode = on;
  scrubLastUseMs = now;
  scrubLastPossibleMs = now;
  ui::setScrubMode(on);
  if (on) {
    beepPair(BEEP_MODE_LOW_HZ, BEEP_MODE_HIGH_HZ, now);
  } else {
    beepPair(BEEP_MODE_HIGH_HZ, BEEP_MODE_LOW_HZ, now);
  }
  out::line("[SCRUB] %s: %s", on ? "on" : "off", why);
}

// Ends scrub mode when it has not been used for a while, and when there is
// no longer a track to scrub (playback stopped, or the companion went away).
void updateScrub(uint32_t now) {
  if (!scrubMode) {
    return;
  }
  if (ui::canSeek(now)) {
    scrubLastPossibleMs = now;
  }
  if (now - scrubLastPossibleMs >= SCRUB_NO_TRACK_MS) {
    setScrub(false, now, "nothing to scrub");
  } else if (now - scrubLastUseMs >= SCRUB_TIMEOUT_MS) {
    setScrub(false, now, "timeout");
  }
}

// Any knob turn, press or touch. Restarts the screen-off timer.
void noteActivity(uint32_t now) { lastActivityMs = now; }

void setScreen(bool on) {
  if (on == screenOn) {
    return;
  }
  screenOn = on;
  if (!on && scrubMode) {
    // Silent: the Mac is going to sleep or nobody is there.
    scrubMode = false;
    ui::setScrubMode(false);
  }
  M5Dial.Display.setBrightness(on ? settings.brightness : 0);
  ui::setScreenOn(on);
  out::line("[SCREEN] %s", on ? "on" : "off");
}

// Decides whether the screen should be lit. It is off while the Mac sleeps,
// and after the idle time with nothing playing. Playback and any touch of the
// controls bring it back.
void updateScreenPower(uint32_t now) {
  const bool asleep = tud_mounted() && tud_suspended();
  if (asleep && !macAsleep) {
    macAsleep = true;
    macAsleepSinceMs = now;
  } else if (!asleep && macAsleep) {
    macAsleep = false;
    noteActivity(now);
  }

  bool wanted;
  if (macAsleep && now - macAsleepSinceMs >= SLEEP_SCREEN_OFF_MS) {
    wanted = false;
  } else if (ui::isPlaying(now)) {
    noteActivity(now);  // so the idle time counts from when playback stops
    wanted = true;
  } else if (settings.screenOffSeconds == 0) {
    wanted = true;
  } else {
    wanted = now - lastActivityMs < settings.screenOffSeconds * 1000UL;
  }
  setScreen(wanted);
}

// SETTINGS payload: brightness, beep volume, flags (bit 0: show title, bit 1:
// art motion), then the screen-off time in seconds as a 16-bit number. See
// docs/protocol.md.
bool handleSettings(const hostlink::Frame& frame, uint32_t now) {
  if (frame.length < 5) {
    return false;
  }
  const uint8_t* p = frame.payload;
  settings.brightness = p[0] < MIN_BRIGHTNESS ? MIN_BRIGHTNESS : p[0];
  settings.beepVolume = p[1];
  settings.showTitle = p[2] & 0x01;
  settings.artMotion = p[2] & 0x02;
  settings.screenOffSeconds = (uint16_t)p[3] | ((uint16_t)p[4] << 8);

  M5Dial.Speaker.setVolume(settings.beepVolume);
  ui::setShowTitle(settings.showTitle);
  ui::setArtMotion(settings.artMotion);
  if (screenOn) {
    M5Dial.Display.setBrightness(settings.brightness);
  }
  noteActivity(now);  // wake the screen so the change can be seen
  return true;
}

// Queues one media key. Returns false if it was dropped.
bool queueKey(uint16_t usage, const char* label) {
  if (!hidReady) {
    out::line("[HID] dropped %s: host not ready", label);
    return false;
  }
  if (keyCount >= KEY_QUEUE_SIZE) {
    out::line("[HID] dropped %s: queue full", label);
    return false;
  }
  keyQueue[(keyHead + keyCount) % KEY_QUEUE_SIZE] = usage;
  keyCount++;
  return true;
}

// Sends queued keys without blocking: press, wait KEY_HOLD_MS, release, next.
void serviceKeyQueue(uint32_t now) {
  if (keyIsDown) {
    if (now - keyDownMs >= KEY_HOLD_MS) {
      ConsumerControl.release();
      keyIsDown = false;
      keysSent++;
    }
    return;
  }
  if (keyCount == 0) {
    return;
  }
  const uint16_t usage = keyQueue[keyHead];
  keyHead = (keyHead + 1) % KEY_QUEUE_SIZE;
  keyCount--;
  ConsumerControl.press(usage);
  keyIsDown = true;
  keyDownMs = now;
}

void pollUsbStatus() {
  const bool mounted = (bool)USB;
  // ready() reads false for a moment while a report is on the wire, so one
  // not-ready reading is ignored. Two in a row means the host has gone.
  static uint8_t notReadyPolls = 0;
  bool ready = Hid.ready() || keyIsDown;
  if (ready) {
    notReadyPolls = 0;
  } else if (++notReadyPolls < 2) {
    ready = hidReady;
  }
  if (mounted == usbMounted && ready == hidReady) {
    return;
  }
  usbMounted = mounted;
  hidReady = ready;
  out::line("[USB] mounted=%d hid_ready=%d", usbMounted, hidReady);
}

void readEncoder(uint32_t now) {
  const long pos = M5Dial.Encoder.read();
  if (pos == encoderPos) {
    if (encoderRemainder != 0 && now - lastEncoderMoveMs >= ENCODER_SETTLE_MS) {
      encoderRemainder = 0;
    }
    return;
  }
  encoderRemainder += (int)(pos - encoderPos) * CLOCKWISE_SIGN;
  encoderPos = pos;
  lastEncoderMoveMs = now;
  encoderHasMoved = true;

  while (encoderRemainder >= COUNTS_PER_CLICK || encoderRemainder <= -COUNTS_PER_CLICK) {
    const bool up = encoderRemainder > 0;
    encoderRemainder += up ? -COUNTS_PER_CLICK : COUNTS_PER_CLICK;
    noteActivity(now);
    if (buttonDown) {
      // A hand turning the knob can press it by accident. Not a click.
      pressTurned = true;
    }
    if (scrubMode) {
      scrubLastUseMs = now;
      if (ui::canSeek(now)) {
        const int seconds = up ? SEEK_SECONDS_PER_CLICK : -SEEK_SECONDS_PER_CLICK;
        seekPendingSeconds += seconds;
        ui::seekBy(seconds, now);
      }
    } else {
      queueKey(up ? CONSUMER_CONTROL_VOLUME_INCREMENT : CONSUMER_CONTROL_VOLUME_DECREMENT,
               up ? "vol +" : "vol -");
      ui::knobTurned(up ? 1 : -1, now);
      if (now - lastVolumeEventMs >= VOLUME_EVENT_GAP_MS) {
        lastVolumeEventMs = now;
        out::line("@EVT vol");
      }
    }
    if (now - lastTickMs >= BEEP_TICK_GAP_MS) {
      lastTickMs = now;
      beep(BEEP_TICK_HZ, BEEP_TICK_MS);
    }
  }
}

// Reports scrub clicks to the companion, several at a time when the knob is
// spun, so that it makes one seek and not a burst of them.
void reportSeek(uint32_t now) {
  if (seekPendingSeconds != 0 && now - lastSeekEventMs >= SEEK_EVENT_GAP_MS) {
    out::line("@EVT seek %d", seekPendingSeconds);
    seekPendingSeconds = 0;
    lastSeekEventMs = now;
  }
}

void readButtonAndTouch(uint32_t now) {
  // A click is a short press and release. One click is play/pause, but it
  // waits DOUBLE_CLICK_MS first: if the button goes down again in that time,
  // the two make a double click, which switches scrub mode on or off.
  if (M5Dial.BtnA.wasPressed()) {
    buttonDown = true;
    pressTurned = false;
    pressStartMs = now;
    buttonEventSeen = true;
    lastButtonEventMs = now;
    noteActivity(now);
    touchSawButton = true;
    if (clickPending) {
      clickPending = false;
      ignoreRelease = true;
      if (scrubMode) {
        setScrub(false, now, "double click");
      } else if (ui::canSeek(now)) {
        setScrub(true, now, "double click");
      } else {
        beep(BEEP_REFUSE_HZ, BEEP_REFUSE_MS);
        out::line("[BTN] double click: nothing to scrub");
      }
    }
  }
  if (M5Dial.BtnA.wasReleased()) {
    buttonDown = false;
    lastButtonEventMs = now;
    if (ignoreRelease) {
      ignoreRelease = false;
    } else if (pressTurned) {
      out::line("[BTN] up: knob turned, ignored");
    } else if (now - pressStartMs > PRESS_MAX_MS) {
      out::line("[BTN] up: held too long, ignored");
    } else {
      beep(BEEP_PRESS_HZ, BEEP_PRESS_MS);
      clickPending = true;
      clickPendingSinceMs = now;
    }
  }
  if (clickPending && now - clickPendingSinceMs >= DOUBLE_CLICK_MS) {
    clickPending = false;
    if (scrubMode) {
      scrubLastUseMs = now;
    }
    queueKey(CONSUMER_CONTROL_PLAY_PAUSE, "play/pause");
    out::line("[BTN] click: play/pause");
  }

  const auto touch = M5Dial.Touch.getDetail();
  ui::setTouch(touch.isPressed(), touch.x, touch.y);
  if (touch.wasPressed()) {
    touchDowns++;
    touchSawButton = buttonDown;
    noteActivity(now);
  }
  if (touch.wasReleased()) {
    const uint32_t heldMs = now - touch.base_msec;
    const int moved = max(abs(touch.distanceX()), abs(touch.distanceY()));
    const bool nearButton =
        touchSawButton || (buttonEventSeen && now - lastButtonEventMs < TAP_BUTTON_GUARD_MS);
    const bool nearKnobTurn = encoderHasMoved && now - lastEncoderMoveMs < TAP_KNOB_GUARD_MS;
    const int x = touch.base_x;

    const char* verdict = "tap";
    if (nearButton) {
      verdict = "ignored: button press";
    } else if (nearKnobTurn) {
      verdict = "ignored: knob turning";
    } else if (heldMs > TAP_MAX_MS) {
      verdict = "ignored: too long";
    } else if (moved > TAP_MAX_MOVE_PX) {
      verdict = "ignored: moved";
    } else if (x <= ZONE_PREVIOUS_MAX_X) {
      beep(BEEP_TAP_HZ, BEEP_TAP_MS);
      queueKey(CONSUMER_CONTROL_SCAN_PREVIOUS, "previous");
      ui::skipTapped(-1, now);
      verdict = "previous";
    } else if (x >= ZONE_NEXT_MIN_X) {
      beep(BEEP_TAP_HZ, BEEP_TAP_MS);
      queueKey(CONSUMER_CONTROL_SCAN_NEXT, "next");
      ui::skipTapped(1, now);
      verdict = "next";
    } else {
      beep(BEEP_TAP_HZ, BEEP_TAP_MS);
      queueKey(CONSUMER_CONTROL_PLAY_PAUSE, "play/pause");
      verdict = "play/pause";
    }
    out::line("[TOUCH] x=%d held=%lums moved=%d -> %s", x, (unsigned long)heldMs, moved, verdict);
    touchSawButton = false;
  }
}

uint32_t readU32(const uint8_t* p) {
  return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

// Reads one string from a payload: a length byte, then that many bytes of
// UTF-8. Moves `pos` past it. Returns false if the payload is too short.
bool readString(const uint8_t* p, size_t n, size_t& pos, String& out) {
  if (pos >= n) {
    return false;
  }
  const size_t length = p[pos++];
  if (pos + length > n) {
    return false;
  }
  out = String();
  out.concat(reinterpret_cast<const char*>(p + pos), length);
  pos += length;
  return true;
}

// IDLE payload: empty, or three strings for the clock (time, AM or PM, date).
bool handleIdle(const hostlink::Frame& frame) {
  String time, suffix, date;
  if (frame.length > 0) {
    size_t pos = 0;
    if (!readString(frame.payload, frame.length, pos, time) ||
        !readString(frame.payload, frame.length, pos, suffix) ||
        !readString(frame.payload, frame.length, pos, date)) {
      return false;
    }
  }
  ui::setIdle(time, suffix, date);
  return true;
}

// Screenshot: each strip of the frame goes out as lines of base64 text.
const char BASE64_CHARS[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const size_t SHOT_BYTES_PER_LINE = 39;    // 52 base64 characters, a whole number of groups
const uint32_t SHOT_LINE_TIMEOUT_MS = 300;

bool sendShotBytes(const uint8_t* bytes, size_t length) {
  char line[80];
  for (size_t offset = 0; offset < length; offset += SHOT_BYTES_PER_LINE) {
    const size_t count = min(SHOT_BYTES_PER_LINE, length - offset);
    size_t n = 0;
    memcpy(line, "@EVT shot ", 10);
    n = 10;
    for (size_t i = 0; i < count; i += 3) {
      const uint8_t a = bytes[offset + i];
      const uint8_t b = i + 1 < count ? bytes[offset + i + 1] : 0;
      const uint8_t c = i + 2 < count ? bytes[offset + i + 2] : 0;
      line[n++] = BASE64_CHARS[a >> 2];
      line[n++] = BASE64_CHARS[((a & 0x03) << 4) | (b >> 4)];
      line[n++] = i + 1 < count ? BASE64_CHARS[((b & 0x0F) << 2) | (c >> 6)] : '=';
      line[n++] = i + 2 < count ? BASE64_CHARS[c & 0x3F] : '=';
    }
    line[n] = 0;
    if (!out::lineWaiting(SHOT_LINE_TIMEOUT_MS, line)) {
      return false;
    }
  }
  feedLoopWDT();  // a whole screenshot takes a few seconds
  return true;
}

// TRACK payload: flags, duration ms, elapsed ms, then title and artist, each
// as a length byte followed by UTF-8. See docs/protocol.md.
bool handleTrack(const hostlink::Frame& frame, uint32_t now) {
  const uint8_t* p = frame.payload;
  const size_t n = frame.length;
  if (n < 11) {
    return false;
  }
  const uint8_t flags = p[0];
  const uint32_t duration = readU32(p + 1);
  const uint32_t elapsed = readU32(p + 5);
  size_t pos = 9;
  String title, artist;
  if (!readString(p, n, pos, title) || !readString(p, n, pos, artist)) {
    return false;
  }
  // Flags: bit 0 playing, bit 1 duration known, bit 2 a LABEL frame follows.
  ui::setTrack(title, artist, flags & 0x01, flags & 0x02, duration, elapsed, flags & 0x04, now);
  return true;
}

void handleFrame(const hostlink::Frame& frame, uint32_t now) {
  const uint32_t startMs = millis();
  bool ok = true;

  // HELLO does not count as "the companion is alive". Only a companion that
  // gets past the handshake and sends real data keeps the screens up.
  if (frame.type != hostlink::MSG_HELLO) {
    ui::linkAlive(now);
  }

  switch (frame.type) {
    case hostlink::MSG_HELLO:
      out::line("@HELLO proto=%u max=%u fw=%s", hostlink::PROTOCOL_VERSION,
                (unsigned)hostlink::MAX_PAYLOAD, FIRMWARE_NAME);
      out::line("[DIAG] boots=%lu reset=%d why=%lu stage=%lu drop=%lu", (unsigned long)rtcBoots,
                (int)esp_reset_reason(), (unsigned long)previousWhy, (unsigned long)previousStage,
                (unsigned long)out::droppedLines());
      ui::logDiagnostics();
      return;

    case hostlink::MSG_ART:
      ok = ui::setArt(frame.payload, frame.length);
      break;

    case hostlink::MSG_TRACK:
      ok = handleTrack(frame, now);
      break;

    case hostlink::MSG_VOLUME:
      if (frame.length >= 2) {
        const uint8_t percent = frame.payload[0];
        ui::setVolume(percent > 100 ? -1 : percent, frame.payload[1] & 0x01);
      } else {
        ok = false;
      }
      break;

    case hostlink::MSG_IDLE:
      ok = handleIdle(frame);
      break;

    case hostlink::MSG_ACCENT:
      if (frame.length >= 3) {
        ui::setAccent(true, frame.payload[0], frame.payload[1], frame.payload[2]);
      } else {
        ui::setAccent(false, 0, 0, 0);
      }
      break;

    case hostlink::MSG_LABEL:
      ok = ui::setLabel(frame.payload, frame.length);
      break;

    case hostlink::MSG_SCREENSHOT:
      ok = ui::capture(frame.length > 0 ? frame.payload[0] : ui::SCENE_CURRENT, now, sendShotBytes);
      break;

    case hostlink::MSG_SETTINGS:
      ok = handleSettings(frame, now);
      break;

    default:
      out::line("@NAK reason=type value=%u", frame.type);
      return;
  }
  out::line("@ACK type=%u ok=%d bytes=%u ms=%lu", frame.type, ok, (unsigned)frame.length,
            (unsigned long)(millis() - startMs));
}

void restartBecause(uint32_t why) {
  rtcWhy = why;
  ESP.restart();
}

// Restarts the firmware if a USB endpoint has stayed stuck. See
// USB_STALL_RESTART_MS.
void checkUsbHealth(uint32_t now) {
  out::tick(now);
  if (out::stalledMs(now) >= USB_STALL_RESTART_MS) {
    restartBecause(WHY_SERIAL_STALLED);
  }

  // The HID endpoint should be free again within milliseconds of each report.
  // While the Mac sleeps the bus is suspended, and that is not a fault.
  const bool stuck = usbMounted && !tud_suspended() && !Hid.ready();
  if (!stuck) {
    hidStalled = false;
  } else if (!hidStalled) {
    hidStalled = true;
    hidStalledSinceMs = now;
  } else if (now - hidStalledSinceMs >= USB_STALL_RESTART_MS) {
    restartBecause(WHY_HID_STALLED);
  }
}

}  // namespace

void setup() {
  // Serial is the USB CDC port here. The core has already started it, and the
  // baud rate has no effect over USB. No waiting for a terminal: the knob has
  // to work with nothing listening.
  Serial.begin(115200);

  if (rtcMagic != RTC_MAGIC) {  // first start since power was applied
    rtcMagic = RTC_MAGIC;
    rtcBoots = 0;
    rtcStage = 0;
    rtcWhy = WHY_NONE;
  }
  rtcBoots++;
  previousStage = rtcStage;
  previousWhy = rtcWhy;
  rtcWhy = WHY_NONE;
  rtcStage = STAGE_SETUP;

  auto cfg = M5.config();
  M5Dial.begin(cfg, true /* encoder */, false /* RFID not used */);
  M5Dial.Display.setBrightness(settings.brightness);
  M5Dial.Speaker.setVolume(settings.beepVolume);

  // The album art buffer is the largest single block (115 KB), so the UI
  // allocates first, while the heap is unbroken.
  const bool artReady = ui::begin();
  const bool linkReady = hostlink::begin();

  ConsumerControl.begin();
  encoderPos = M5Dial.Encoder.read();

  out::line("[SYS] Dial Media Knob, firmware %s", FIRMWARE_NAME);
  if (!artReady) {
    out::line("[UI] no memory for the art buffer");
  }
  if (!linkReady) {
    out::line("[LINK] no memory for the receive buffer");
  }

  // If the main loop ever stops for 5 seconds, the chip restarts itself.
  enableLoopWDT();
}

void loop() {
  rtcStage = STAGE_UPDATE;
  M5Dial.update();
  const uint32_t now = millis();

  rtcStage = STAGE_ENCODER;
  readEncoder(now);
  reportSeek(now);
  rtcStage = STAGE_BUTTON_TOUCH;
  readButtonAndTouch(now);
  updateScrub(now);
  serviceBeeps(now);
  rtcStage = STAGE_KEYS;
  serviceKeyQueue(now);

  rtcStage = STAGE_LINK_POLL;
  hostlink::Frame frame;
  if (hostlink::poll(now, frame)) {
    rtcStage = STAGE_FRAME;
    handleFrame(frame, now);
  }

  rtcStage = STAGE_UI;
  updateScreenPower(now);
  ui::tick(now);

  rtcStage = STAGE_STATUS;
  if (now - lastPollMs >= STATUS_POLL_MS) {
    lastPollMs = now;
    pollUsbStatus();
  }
  checkUsbHealth(now);
  if (now - lastHeartbeatMs >= HEARTBEAT_MS) {
    lastHeartbeatMs = now;
    out::line("[SYS] up=%lu heap=%u keys=%lu ok=%lu bad=%lu drop=%lu", (unsigned long)(now / 1000),
              (unsigned)ESP.getFreeHeap(), (unsigned long)keysSent,
              (unsigned long)hostlink::stats().framesOk, (unsigned long)hostlink::stats().framesBad,
              (unsigned long)out::droppedLines());
  }
}

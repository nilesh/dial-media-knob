// Host link: receives framed messages from the Mac companion over USB serial.
// The wire format is defined in docs/protocol.md. Keep the two in step.
#pragma once

#include <Arduino.h>

namespace hostlink {

const uint8_t PROTOCOL_VERSION = 4;
const size_t MAX_PAYLOAD = 40 * 1024;  // bytes. A 240x240 JPEG is 10 to 25 KB

// Message types, host to device.
const uint8_t MSG_HELLO = 0x01;   // no payload. The device answers with an @HELLO line
const uint8_t MSG_ART = 0x02;     // one baseline JPEG, 240x240. Empty: the track has no art
const uint8_t MSG_TRACK = 0x03;   // title, artist, playing state, duration, position
const uint8_t MSG_VOLUME = 0x04;  // the Mac's output volume
const uint8_t MSG_IDLE = 0x05;    // nothing is playing. May carry the time and date to show
const uint8_t MSG_SETTINGS = 0x06;  // brightness, beeps, title on or off, screen-off time
const uint8_t MSG_ACCENT = 0x07;    // ring colour taken from the album art
const uint8_t MSG_LABEL = 0x08;     // title and artist as a picture, drawn on the Mac
const uint8_t MSG_SCREENSHOT = 0x09;  // send back a picture of the screen

struct Frame {
  uint8_t type = 0;
  const uint8_t* payload = nullptr;  // valid until the next call to poll()
  size_t length = 0;
};

struct Stats {
  uint32_t framesOk = 0;
  uint32_t framesBad = 0;
};

// Allocates the payload buffer and enlarges the serial receive buffer.
// Returns false if memory could not be allocated.
bool begin();

// Reads whatever bytes have arrived, without blocking. Returns true when a
// complete frame with a good checksum is ready in `out`. Bad frames are
// answered with an @NAK line and dropped.
bool poll(uint32_t now, Frame& out);

const Stats& stats();

}  // namespace hostlink

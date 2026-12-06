// Serial output to the Mac that can never block the main loop.
//
// The Arduino core's Serial.write() waits forever for buffer space while a
// program on the Mac has the port open. If the USB serial endpoint stalls, that
// wait never ends and the whole firmware freezes. Everything the firmware
// prints goes through out::line() instead, which gives up after a few
// milliseconds and drops the line.
#pragma once

#include <Arduino.h>

namespace out {

// Prints one line (the newline is added). Lines longer than 62 characters are
// cut, so that each fits the 64-byte USB buffer in one piece.
void line(const char* format, ...) __attribute__((format(printf, 1, 2)));

// Like line(), but waits up to `timeoutMs` for room instead of dropping the
// line. Only for bulk transfers the Mac has asked for, such as a screenshot.
// Returns false if the line could not be sent.
bool lineWaiting(uint32_t timeoutMs, const char* text);

// Call every loop. Tracks whether queued output is draining.
void tick(uint32_t now);

// How long output has sat undelivered while a program is listening, in ms.
// 0 when output is flowing. A healthy link drains within a few milliseconds.
uint32_t stalledMs(uint32_t now);

uint32_t droppedLines();

}  // namespace out

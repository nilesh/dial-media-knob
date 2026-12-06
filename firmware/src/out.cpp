#include "out.h"

#include <stdarg.h>

#include "esp32-hal-tinyusb.h"

namespace out {

namespace {

const size_t MAX_LINE = 63;       // text plus the newline. The USB serial buffer holds 64
const uint32_t WAIT_FOR_SPACE_MS = 10;
const uint8_t CDC_PORT = 0;

uint32_t dropped = 0;
bool backlog = false;             // output is sitting in the buffer
uint32_t backlogSinceMs = 0;

}  // namespace

void line(const char* format, ...) {
  char buffer[MAX_LINE + 1];
  va_list args;
  va_start(args, format);
  int length = vsnprintf(buffer, MAX_LINE, format, args);
  va_end(args);
  if (length < 0) {
    return;
  }
  if (length > static_cast<int>(MAX_LINE) - 1) {
    length = MAX_LINE - 1;
  }
  buffer[length++] = '\n';

  if (!tud_cdc_n_connected(CDC_PORT)) {
    return;  // nothing on the Mac has the port open
  }
  const uint32_t startMs = millis();
  while (tud_cdc_n_write_available(CDC_PORT) < static_cast<uint32_t>(length)) {
    if (millis() - startMs >= WAIT_FOR_SPACE_MS) {
      dropped++;
      return;
    }
    delay(1);
  }
  // There is room for the whole line, so this returns without waiting.
  Serial.write(reinterpret_cast<const uint8_t*>(buffer), length);
}

bool lineWaiting(uint32_t timeoutMs, const char* text) {
  char buffer[MAX_LINE + 1];
  size_t length = strnlen(text, MAX_LINE - 1);
  memcpy(buffer, text, length);
  buffer[length++] = '\n';

  const uint32_t startMs = millis();
  while (true) {
    if (!tud_cdc_n_connected(CDC_PORT)) {
      return false;
    }
    if (tud_cdc_n_write_available(CDC_PORT) >= length) {
      Serial.write(reinterpret_cast<const uint8_t*>(buffer), length);
      return true;
    }
    if (millis() - startMs >= timeoutMs) {
      return false;
    }
    delay(1);
  }
}

void tick(uint32_t now) {
  const bool waiting = tud_cdc_n_connected(CDC_PORT) &&
                       tud_cdc_n_write_available(CDC_PORT) < CONFIG_TINYUSB_CDC_TX_BUFSIZE;
  if (!waiting) {
    backlog = false;
  } else if (!backlog) {
    backlog = true;
    backlogSinceMs = now;
  }
}

uint32_t stalledMs(uint32_t now) { return backlog ? now - backlogSinceMs : 0; }

uint32_t droppedLines() { return dropped; }

}  // namespace out

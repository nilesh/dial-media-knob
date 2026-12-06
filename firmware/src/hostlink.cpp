#include "hostlink.h"

#include "out.h"

namespace hostlink {

namespace {

const uint8_t MAGIC_0 = 'D';
const uint8_t MAGIC_1 = 'K';
const size_t HEADER_BYTES = 6;  // version, type, length (u32 little-endian)
const size_t CRC_BYTES = 4;
const size_t RX_BUFFER_BYTES = 16384;
const uint32_t FRAME_TIMEOUT_MS = 1000;  // a frame that stalls this long is dropped

enum class State { Magic0, Magic1, Header, Payload, Crc };

State state = State::Magic0;
uint8_t header[HEADER_BYTES];
uint8_t crcBytes[CRC_BYTES];
size_t fieldPos = 0;
uint8_t* payload = nullptr;
size_t payloadLength = 0;
uint32_t lastByteMs = 0;
Stats counters;
uint32_t crcTable[256];

void buildCrcTable() {
  for (uint32_t i = 0; i < 256; i++) {
    uint32_t c = i;
    for (int bit = 0; bit < 8; bit++) {
      c = (c & 1) ? (0xEDB88320u ^ (c >> 1)) : (c >> 1);
    }
    crcTable[i] = c;
  }
}

// Standard CRC-32 (the zlib and PNG one), fed in pieces.
uint32_t crcUpdate(uint32_t crc, const uint8_t* data, size_t length) {
  for (size_t i = 0; i < length; i++) {
    crc = crcTable[(crc ^ data[i]) & 0xFF] ^ (crc >> 8);
  }
  return crc;
}

void reject(const char* reason) {
  counters.framesBad++;
  state = State::Magic0;
  fieldPos = 0;
  out::line("@NAK reason=%s", reason);
}

}  // namespace

bool begin() {
  buildCrcTable();
  Serial.setRxBufferSize(RX_BUFFER_BYTES);
  if (payload == nullptr) {
    payload = static_cast<uint8_t*>(malloc(MAX_PAYLOAD));
  }
  return payload != nullptr;
}

const Stats& stats() { return counters; }

bool poll(uint32_t now, Frame& out) {
  if (payload == nullptr) {
    return false;
  }
  if (state != State::Magic0 && now - lastByteMs > FRAME_TIMEOUT_MS) {
    reject("timeout");
  }

  int available = Serial.available();
  while (available > 0) {
    lastByteMs = now;

    if (state == State::Payload) {
      // Bulk copy: this is where nearly all the bytes go.
      size_t want = payloadLength - fieldPos;
      if (want > static_cast<size_t>(available)) {
        want = static_cast<size_t>(available);
      }
      const size_t got = Serial.read(payload + fieldPos, want);
      if (got == 0) {
        break;
      }
      fieldPos += got;
      available -= static_cast<int>(got);
      if (fieldPos == payloadLength) {
        state = State::Crc;
        fieldPos = 0;
      }
      continue;
    }

    const int value = Serial.read();
    if (value < 0) {
      break;
    }
    available--;
    const uint8_t b = static_cast<uint8_t>(value);

    switch (state) {
      case State::Magic0:
        if (b == MAGIC_0) {
          state = State::Magic1;
        }
        break;

      case State::Magic1:
        if (b == MAGIC_1) {
          state = State::Header;
          fieldPos = 0;
        } else {
          state = (b == MAGIC_0) ? State::Magic1 : State::Magic0;
        }
        break;

      case State::Header:
        header[fieldPos++] = b;
        if (fieldPos == HEADER_BYTES) {
          payloadLength = static_cast<size_t>(header[2]) |
                          (static_cast<size_t>(header[3]) << 8) |
                          (static_cast<size_t>(header[4]) << 16) |
                          (static_cast<size_t>(header[5]) << 24);
          fieldPos = 0;
          if (header[0] != PROTOCOL_VERSION) {
            reject("version");
          } else if (payloadLength > MAX_PAYLOAD) {
            reject("length");
          } else {
            state = (payloadLength == 0) ? State::Crc : State::Payload;
          }
        }
        break;

      case State::Crc:
        crcBytes[fieldPos++] = b;
        if (fieldPos == CRC_BYTES) {
          const uint32_t sent = static_cast<uint32_t>(crcBytes[0]) |
                                (static_cast<uint32_t>(crcBytes[1]) << 8) |
                                (static_cast<uint32_t>(crcBytes[2]) << 16) |
                                (static_cast<uint32_t>(crcBytes[3]) << 24);
          uint32_t crc = 0xFFFFFFFFu;
          crc = crcUpdate(crc, header, HEADER_BYTES);
          crc = crcUpdate(crc, payload, payloadLength);
          crc ^= 0xFFFFFFFFu;
          if (crc != sent) {
            reject("crc");
            break;
          }
          counters.framesOk++;
          state = State::Magic0;
          fieldPos = 0;
          out.type = header[1];
          out.payload = payload;
          out.length = payloadLength;
          return true;  // bytes still waiting are picked up on the next call
        }
        break;

      case State::Payload:
        break;  // handled above
    }
  }
  return false;
}

}  // namespace hostlink

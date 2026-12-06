#include "ui.h"

#include <M5Dial.h>

#include "out.h"

namespace ui {

namespace {

// ---- Layout (pixels, on the 240 x 240 round screen) -------------------------

const int SCREEN = 240;
const int CENTRE = 120;
const int BAND_ROWS = 40;  // the frame is composed and pushed in strips of this height

const int RING_OUTER = 120;
const int RING_INNER = 113;
const int TITLE_BAND_TOP = 151;  // rows from here down are darkened behind the text
const int TITLE_Y = 172;
const int ARTIST_Y = 194;
const int TITLE_MAX_WIDTH = 168;
const int ARTIST_MAX_WIDTH = 142;
const int SKIP_ZONE = 80;

// The title and artist picture from the Mac. Its first text line is centred
// 12 rows down, which lands on TITLE_Y.
const int LABEL_MAX_WIDTH = 176;
const int LABEL_MAX_HEIGHT = 48;
const int LABEL_TOP = TITLE_Y - 12;

// ---- Art motion --------------------------------------------------------------

// The round screen hides the corners of the square art, and the progress ring
// covers its outer 7 pixels. So the art can slide a few pixels without
// showing an edge. Past the ring, the art's edge pixels are repeated.
//
// The art moves in quarter-pixel steps. Positions between pixels are made by
// blending neighbouring pixels, which is what makes the motion look smooth.
const int MAX_SHIFT = 10;            // pixels, when leaning fully towards a finger
const float DRIFT_PIXELS = 6.0f;     // how far the slow drift wanders each way
const uint32_t DRIFT_PERIOD_X_MS = 23000;
const uint32_t DRIFT_PERIOD_Y_MS = 31000;  // different, so the path does not repeat quickly
const uint32_t MOTION_STEP_MS = 33;
const float MOTION_EASE = 0.22f;     // share of the remaining distance covered per step
const int STEPS_PER_PIXEL = 4;
const int BLEND_PER_STEP = 32 / STEPS_PER_PIXEL;  // blend weights are out of 32

// ---- Timing ----------------------------------------------------------------

const uint32_t LINK_TIMEOUT_MS = 6000;  // companion sends something every 2 s
const uint32_t VOLUME_SHOW_MS = 1500;
const uint32_t SEEK_HOLD_MS = 1200;     // after a scrub click, trust the Dial's position this long
const uint32_t SKIP_SHOW_MS = 500;
const uint32_t LABEL_WAIT_MS = 600;     // how long to hold back built-in text for a label
const uint32_t MIN_FRAME_MS = 33;

// ---- Colours (0xRRGGBB) ------------------------------------------------------

const uint32_t COLOUR_ACCENT = 0x7C83FFu;
const uint32_t COLOUR_WHITE = 0xFFFFFFu;
const uint32_t COLOUR_TEXT_SOFT = 0xD6D6D6u;
const uint32_t COLOUR_TEXT_DIM = 0xA8A8A8u;
const uint32_t COLOUR_RING_TRACK = 0x3A3A3Eu;
const uint32_t COLOUR_ARC_TRACK = 0x55555Au;
const uint32_t COLOUR_NO_ART = 0x1A1A1Cu;
const uint32_t COLOUR_BLACK = 0x000000u;

// How much of the art's brightness is kept, out of 256.
const uint16_t KEEP_TITLE_BAND = 72;  // 28 %
const uint16_t KEEP_OVERLAY = 66;     // 26 %
const uint16_t KEEP_PAUSED = 77;      // 30 %

// macOS moves the volume in sixteenths per key press.
const float VOLUME_STEP = 100.0f / 16.0f;

enum class Screen { NoCompanion, NothingPlaying, NowPlaying };

// ---- Buffers ---------------------------------------------------------------

M5Canvas artSprite;  // 240 x 240, the decoded album art (115 KB)
M5Canvas band;       // 240 x 40, one strip of the frame being composed (19 KB)
bool bandReady = false;
bool artSpriteReady = false;
bool artLoaded = false;  // artSprite holds something to show

uint8_t labelAlpha[LABEL_MAX_WIDTH * LABEL_MAX_HEIGHT];
int labelWidth = 0;   // 0: no label
int labelHeight = 0;
bool labelExpected = false;
uint32_t labelExpectedSinceMs = 0;

// Two rows of art being blended, in the spread-out form `spread` makes.
uint32_t blendRowA[SCREEN];
uint32_t blendRowB[SCREEN];

// ---- State -----------------------------------------------------------------

bool linkSeen = false;
uint32_t lastFrameMs = 0;
bool idle = true;
String idleTime;
String idleSuffix;
String idleDate;

String trackTitle;
String trackArtist;
String titleFitted;
String artistFitted;
bool playing = false;
bool hasDuration = false;
uint32_t durationMs = 0;
uint32_t elapsedAtSyncMs = 0;
uint32_t syncMs = 0;

uint32_t accent = COLOUR_ACCENT;

float volume = -1.0f;  // negative: unknown
bool muted = false;
int volumeDirection = 0;
bool volumeOverlay = false;
uint32_t volumeShownMs = 0;

bool scrubMode = false;       // the knob scrubs through the track; the position is on screen
bool localSeek = false;       // the position was moved here and the Mac may not have caught up
uint32_t localSeekMs = 0;
int lastScrubSecond = -1;

int skipDirection = 0;
bool skipOverlay = false;
uint32_t skipShownMs = 0;

bool showTitle = true;
bool screenOn = true;

bool artMotion = true;
bool touching = false;
int touchX = CENTRE;
int touchY = CENTRE;
float shiftX = 0.0f;   // where the art is heading, in pixels
float shiftY = 0.0f;
int drawnStepsX = 0;   // where it is drawn, in quarter pixels
int drawnStepsY = 0;
uint32_t lastMotionMs = 0;

bool dirty = true;
uint32_t lastDrawMs = 0;
uint32_t lastRenderTookMs = 0;
Screen lastScreen = Screen::NoCompanion;
int lastRingStep = -1;

// ---- Helpers ---------------------------------------------------------------

Screen currentScreen(uint32_t now) {
  if (!linkSeen || now - lastFrameMs > LINK_TIMEOUT_MS) {
    return Screen::NoCompanion;
  }
  return idle ? Screen::NothingPlaying : Screen::NowPlaying;
}

uint32_t elapsedMs(uint32_t now) {
  uint32_t elapsed = elapsedAtSyncMs + (playing ? now - syncMs : 0);
  if (hasDuration && elapsed > durationMs) {
    elapsed = durationMs;
  }
  return elapsed;
}

// Track position as a fraction, or a negative value if the length is unknown.
float progress(uint32_t now) {
  if (!hasDuration || durationMs == 0) {
    return -1.0f;
  }
  return static_cast<float>(elapsedMs(now)) / static_cast<float>(durationMs);
}

// "3:07", or "1:02:33" from an hour up.
String clockText(uint32_t ms) {
  const uint32_t total = ms / 1000;
  const uint32_t hours = total / 3600;
  const uint32_t minutes = (total / 60) % 60;
  const uint32_t seconds = total % 60;
  char text[16];
  if (hours > 0) {
    snprintf(text, sizeof(text), "%lu:%02lu:%02lu", (unsigned long)hours, (unsigned long)minutes,
             (unsigned long)seconds);
  } else {
    snprintf(text, sizeof(text), "%lu:%02lu", (unsigned long)minutes, (unsigned long)seconds);
  }
  return String(text);
}

// Sprite pixels are RGB565 with the bytes swapped. `spread` moves the three
// colours apart inside a 32-bit number, so that one multiplication scales all
// three at once. `pack` undoes it.
const uint32_t SPREAD_MASK = 0x07E0F81Fu;

inline uint32_t spread(uint16_t pixel) {
  const uint32_t c = __builtin_bswap16(pixel);
  return (c | (c << 16)) & SPREAD_MASK;
}

inline uint16_t pack(uint32_t value) {
  value &= SPREAD_MASK;
  return __builtin_bswap16(static_cast<uint16_t>(value | (value >> 16)));
}

// Darkens pixels in place.
void darken(uint16_t* pixels, int count, uint16_t keep) {
  for (int i = 0; i < count; i++) {
    const uint16_t v = __builtin_bswap16(pixels[i]);
    const uint16_t r = (((v >> 11) & 0x1F) * keep) >> 8;
    const uint16_t g = (((v >> 5) & 0x3F) * keep) >> 8;
    const uint16_t b = ((v & 0x1F) * keep) >> 8;
    pixels[i] = __builtin_bswap16(static_cast<uint16_t>((r << 11) | (g << 5) | b));
  }
}

inline int clampIndex(int value) { return value < 0 ? 0 : (value >= SCREEN ? SCREEN - 1 : value); }

// Splits a position in quarter pixels into whole pixels and a blend weight.
// The whole part rounds down, also for negative positions.
void splitSteps(int steps, int& whole, int& weight) {
  whole = steps >= 0 ? steps / STEPS_PER_PIXEL : -((-steps + STEPS_PER_PIXEL - 1) / STEPS_PER_PIXEL);
  weight = (steps - whole * STEPS_PER_PIXEL) * BLEND_PER_STEP;
}

// One row of the album art, slid sideways, in spread form. Columns that slide
// in from outside the art repeat its edge.
void slideArtRow(uint32_t* out, int sourceY, int wholeX, int weightX) {
  const auto* row =
      static_cast<const uint16_t*>(artSprite.getBuffer()) + clampIndex(sourceY) * SCREEN;
  if (weightX == 0) {
    for (int x = 0; x < SCREEN; x++) {
      out[x] = spread(row[clampIndex(x - wholeX)]);
    }
    return;
  }
  for (int x = 0; x < SCREEN; x++) {
    const uint32_t near = spread(row[clampIndex(x - wholeX)]);
    const uint32_t far = spread(row[clampIndex(x - wholeX - 1)]);
    out[x] = ((near * (32 - weightX) + far * weightX) >> 5) & SPREAD_MASK;
  }
}

// Fills one strip with album art at its current position.
void copyArtBand(uint16_t* out, int top) {
  int wholeX, weightX, wholeY, weightY;
  splitSteps(drawnStepsX, wholeX, weightX);
  splitSteps(drawnStepsY, wholeY, weightY);

  if (weightX == 0 && weightY == 0 && wholeX == 0) {
    // The common case when the art is still: plain copies.
    const auto* art = static_cast<const uint16_t*>(artSprite.getBuffer());
    for (int row = 0; row < BAND_ROWS; row++) {
      memcpy(out + row * SCREEN, art + clampIndex(top + row - wholeY) * SCREEN,
             SCREEN * sizeof(uint16_t));
    }
    return;
  }

  uint32_t* near = blendRowA;
  uint32_t* far = blendRowB;
  if (weightY != 0) {
    slideArtRow(far, top - wholeY - 1, wholeX, weightX);
  }
  for (int row = 0; row < BAND_ROWS; row++) {
    slideArtRow(near, top + row - wholeY, wholeX, weightX);
    uint16_t* line = out + row * SCREEN;
    if (weightY == 0) {
      for (int x = 0; x < SCREEN; x++) {
        line[x] = pack(near[x]);
      }
    } else {
      for (int x = 0; x < SCREEN; x++) {
        line[x] = pack((near[x] * (32 - weightY) + far[x] * weightY) >> 5);
      }
    }
    // This row is the next row's upper neighbour.
    uint32_t* swap = near;
    near = far;
    far = swap;
  }
}

// Blends the Mac-drawn title and artist over one strip, as white text.
void blendLabel(uint16_t* out, int top) {
  if (labelWidth == 0) {
    return;
  }
  const int left = CENTRE - labelWidth / 2;
  const uint32_t white = spread(0xFFFF);
  for (int row = 0; row < BAND_ROWS; row++) {
    const int labelRow = top + row - LABEL_TOP;
    if (labelRow < 0 || labelRow >= labelHeight) {
      continue;
    }
    const uint8_t* alpha = labelAlpha + labelRow * labelWidth;
    uint16_t* line = out + row * SCREEN + left;
    for (int x = 0; x < labelWidth; x++) {
      const uint32_t weight = alpha[x] >> 3;  // 0 to 31
      if (weight != 0) {
        line[x] = pack((spread(line[x]) * (32 - weight) + white * weight) >> 5);
      }
    }
  }
}

// An arc between two angles in degrees. 0 is 3 o'clock, angles grow clockwise.
// Handles arcs that cross 360.
void arc(LovyanGFX& g, int x, int y, int r0, int r1, float from, float to, uint32_t colour) {
  if (to <= from) {
    return;
  }
  if (to - from >= 360.0f) {
    g.fillArc(x, y, r0, r1, 0.0f, 360.0f, colour);
    return;
  }
  while (from >= 360.0f) {
    from -= 360.0f;
    to -= 360.0f;
  }
  if (to <= 360.0f) {
    g.fillArc(x, y, r0, r1, from, to, colour);
  } else {
    g.fillArc(x, y, r0, r1, from, 360.0f, colour);
    g.fillArc(x, y, r0, r1, 0.0f, to - 360.0f, colour);
  }
}

void text(LovyanGFX& g, const lgfx::IFont* font, const String& value, int y, uint32_t colour,
          int x = CENTRE, lgfx::textdatum_t datum = middle_center) {
  if (y < -60 || y > BAND_ROWS + 60) {
    return;  // nowhere near this strip
  }
  g.setFont(font);
  g.setTextDatum(datum);
  g.setTextColor(colour);
  g.drawString(value, x, y);
}

// Shortens a string to fit a width, ending in "..." if it was cut.
String fitted(const String& value, const lgfx::IFont* font, int maxWidth) {
  band.setFont(font);
  if (band.textWidth(value) <= maxWidth) {
    return value;
  }
  String cut = value;
  while (cut.length() > 0) {
    // Remove one whole UTF-8 character: its continuation bytes, then its lead.
    unsigned int end = cut.length();
    while (end > 1 && (static_cast<uint8_t>(cut[end - 1]) & 0xC0) == 0x80) {
      end--;
    }
    cut.remove(end - 1);
    cut.trim();
    const String candidate = cut + "...";
    if (band.textWidth(candidate) <= maxWidth) {
      return candidate;
    }
  }
  return String("...");
}

// ---- Drawing: every y below is in screen coordinates minus the strip's top --

void drawNoteIcon(LovyanGFX& g, int cx, int cy, uint32_t colour) {
  g.fillCircle(cx - 12, cy + 14, 7, colour);
  g.fillCircle(cx + 12, cy + 10, 7, colour);
  g.fillRect(cx - 7, cy - 14, 3, 28, colour);
  g.fillRect(cx + 17, cy - 18, 3, 28, colour);
  g.fillTriangle(cx - 7, cy - 14, cx + 20, cy - 18, cx + 20, cy - 11, colour);
  g.fillTriangle(cx - 7, cy - 14, cx - 7, cy - 7, cx + 20, cy - 11, colour);
}

void drawRing(LovyanGFX& g, int oy, uint32_t now) {
  const int y = CENTRE - oy;
  g.fillArc(CENTRE, y, RING_OUTER, RING_INNER, 0.0f, 360.0f, COLOUR_RING_TRACK);
  const float p = progress(now);
  if (p > 0.0f) {
    arc(g, CENTRE, y, RING_OUTER, RING_INNER, 270.0f, 270.0f + 360.0f * p, accent);
  }
}

// The title and artist in the Dial's own font. Used when the Mac has not sent
// them as a picture.
void drawTitle(LovyanGFX& g, int oy) {
  text(g, &fonts::efontJA_16_b, titleFitted, TITLE_Y - oy, COLOUR_WHITE);
  text(g, &fonts::efontJA_14, artistFitted, ARTIST_Y - oy, COLOUR_TEXT_SOFT);
}

void drawPaused(LovyanGFX& g, int oy) {
  g.fillRoundRect(96, 78 - oy, 16, 56, 4, COLOUR_WHITE);
  g.fillRoundRect(128, 78 - oy, 16, 56, 4, COLOUR_WHITE);
  text(g, &fonts::FreeSans9pt7b, "Paused", 158 - oy, COLOUR_TEXT_SOFT);
}

void drawSkip(LovyanGFX& g, int oy) {
  const int y = CENTRE - oy;
  if (skipDirection > 0) {
    g.fillTriangle(183, y - 16, 183, y + 16, 205, y, COLOUR_WHITE);
    g.fillRect(207, y - 16, 5, 33, COLOUR_WHITE);
  } else {
    g.fillTriangle(57, y - 16, 57, y + 16, 35, y, COLOUR_WHITE);
    g.fillRect(28, y - 16, 5, 33, COLOUR_WHITE);
  }
}

void drawSpeaker(LovyanGFX& g, int cx, int cy) {
  g.fillRect(cx - 13, cy - 4, 7, 9, COLOUR_WHITE);
  g.fillTriangle(cx - 6, cy - 4, cx + 2, cy - 11, cx + 2, cy + 11, COLOUR_WHITE);
  g.fillTriangle(cx - 6, cy - 4, cx - 6, cy + 4, cx + 2, cy + 11, COLOUR_WHITE);
  if (muted) {
    g.drawLine(cx + 7, cy - 6, cx + 17, cy + 6, COLOUR_WHITE);
    g.drawLine(cx + 8, cy - 6, cx + 18, cy + 6, COLOUR_WHITE);
    g.drawLine(cx + 17, cy - 6, cx + 7, cy + 6, COLOUR_WHITE);
    g.drawLine(cx + 18, cy - 6, cx + 8, cy + 6, COLOUR_WHITE);
  } else {
    arc(g, cx + 2, cy, 9, 7, 315.0f, 405.0f, COLOUR_WHITE);
    arc(g, cx + 2, cy, 15, 13, 315.0f, 405.0f, COLOUR_WHITE);
  }
}

void drawVolume(LovyanGFX& g, int oy) {
  const int y = CENTRE - oy;
  // A 270 degree arc that opens at the bottom, like a dial.
  arc(g, CENTRE, y, 108, 97, 135.0f, 405.0f, COLOUR_ARC_TRACK);
  if (volume >= 0.0f && !muted) {
    arc(g, CENTRE, y, 108, 97, 135.0f, 135.0f + 270.0f * (volume / 100.0f), accent);
  }
  drawSpeaker(g, CENTRE, 68 - oy);
  if (volume >= 0.0f) {
    text(g, &fonts::DejaVu56, String(static_cast<int>(volume + 0.5f)), 122 - oy, COLOUR_WHITE);
  } else {
    // Volume unknown (no companion): show only which way the knob went.
    text(g, &fonts::DejaVu56, volumeDirection > 0 ? "+" : "-", 122 - oy, COLOUR_WHITE);
  }
  text(g, &fonts::FreeSans9pt7b, muted ? "Muted" : "Volume", 168 - oy, COLOUR_TEXT_SOFT);
}

void drawSeek(LovyanGFX& g, int oy, uint32_t now) {
  text(g, &fonts::FreeSans9pt7b, "Scrub", 72 - oy, COLOUR_TEXT_SOFT);
  text(g, &fonts::DejaVu40, clockText(elapsedMs(now)), 116 - oy, COLOUR_WHITE);
  text(g, &fonts::FreeSans9pt7b, String("of ") + clockText(durationMs), 156 - oy, COLOUR_TEXT_SOFT);
  text(g, &fonts::efontJA_14, "Double-click to exit", 192 - oy, COLOUR_TEXT_DIM);
}

void drawNothingPlaying(LovyanGFX& g, int oy) {
  if (idleTime.length() == 0) {
    drawNoteIcon(g, CENTRE, 80 - oy, COLOUR_TEXT_DIM);
    text(g, &fonts::FreeSansBold9pt7b, "Nothing playing", 128 - oy, COLOUR_WHITE);
    text(g, &fonts::Font2, "Start something", 152 - oy, COLOUR_TEXT_DIM);
    text(g, &fonts::Font2, "on the Mac", 170 - oy, COLOUR_TEXT_DIM);
    return;
  }
  // A clock: the time large, AM or PM small beside it, the date underneath.
  band.setFont(&fonts::DejaVu56);
  const int timeWidth = band.textWidth(idleTime);
  band.setFont(&fonts::FreeSansBold9pt7b);
  const int suffixWidth = idleSuffix.length() > 0 ? band.textWidth(idleSuffix) + 6 : 0;
  const int left = CENTRE - (timeWidth + suffixWidth) / 2;
  text(g, &fonts::DejaVu56, idleTime, 104 - oy, COLOUR_WHITE, left, middle_left);
  if (suffixWidth > 0) {
    text(g, &fonts::FreeSansBold9pt7b, idleSuffix, 118 - oy, COLOUR_TEXT_SOFT, left + timeWidth + 6,
         middle_left);
  }
  text(g, &fonts::FreeSans9pt7b, idleDate, 150 - oy, COLOUR_TEXT_SOFT);
  text(g, &fonts::Font2, "Nothing playing", 178 - oy, COLOUR_TEXT_DIM);
}

void drawNoCompanion(LovyanGFX& g, int oy) {
  // A plug.
  g.fillRect(111, 60 - oy, 4, 12, COLOUR_ACCENT);
  g.fillRect(125, 60 - oy, 4, 12, COLOUR_ACCENT);
  g.fillRoundRect(105, 72 - oy, 30, 18, 5, COLOUR_ACCENT);
  g.fillRect(118, 90 - oy, 4, 12, COLOUR_ACCENT);
  text(g, &fonts::FreeSansBold9pt7b, "Controls only", 128 - oy, COLOUR_WHITE);
  text(g, &fonts::Font2, "Run the Mac companion", 152 - oy, COLOUR_TEXT_DIM);
  text(g, &fonts::Font2, "to show art", 170 - oy, COLOUR_TEXT_DIM);
}

// True when the title should be drawn from the Mac's picture, not the Dial's
// own font.
bool useLabel(uint32_t now) {
  if (labelWidth > 0) {
    return true;
  }
  // The picture is on its way: draw nothing for a moment, not the fallback.
  return labelExpected && now - labelExpectedSinceMs < LABEL_WAIT_MS;
}

// Builds one strip of the frame: background first, then everything on top.
void composeBand(int top, Screen screen, uint32_t now) {
  const bool showArt = screen == Screen::NowPlaying && artLoaded;
  const bool overlay = volumeOverlay || scrubMode;
  const bool titleShown = showTitle && playing && !overlay;
  auto* out = static_cast<uint16_t*>(band.getBuffer());

  if (showArt) {
    copyArtBand(out, top);
    for (int row = 0; row < BAND_ROWS; row++) {
      uint16_t* line = out + row * SCREEN;
      if (overlay) {
        darken(line, SCREEN, KEEP_OVERLAY);
      } else if (!playing) {
        darken(line, SCREEN, KEEP_PAUSED);
      } else if (showTitle && top + row >= TITLE_BAND_TOP) {
        darken(line, SCREEN, KEEP_TITLE_BAND);
      } else if (skipOverlay) {
        darken(skipDirection > 0 ? line + (SCREEN - SKIP_ZONE) : line, SKIP_ZONE, KEEP_OVERLAY);
      }
    }
  } else {
    band.fillScreen(screen == Screen::NowPlaying ? COLOUR_NO_ART : COLOUR_BLACK);
  }

  if (volumeOverlay) {
    if (screen == Screen::NowPlaying) {
      drawRing(band, top, now);
    }
    drawVolume(band, top);
    return;
  }
  if (scrubMode && screen == Screen::NowPlaying) {
    drawRing(band, top, now);
    drawSeek(band, top, now);
    return;
  }
  if (skipOverlay && screen != Screen::NowPlaying) {
    drawSkip(band, top);
    return;
  }
  switch (screen) {
    case Screen::NoCompanion:
      drawNoCompanion(band, top);
      break;
    case Screen::NothingPlaying:
      drawNothingPlaying(band, top);
      break;
    case Screen::NowPlaying:
      if (titleShown) {
        if (labelWidth > 0) {
          blendLabel(out, top);
        } else if (!useLabel(now)) {
          drawTitle(band, top);
        }
      }
      drawRing(band, top, now);
      if (!playing) {
        drawPaused(band, top);
      }
      if (skipOverlay) {
        drawSkip(band, top);
      }
      break;
  }
}

void render(Screen screen, uint32_t now) {
  const uint32_t startMs = millis();
  auto& display = M5.Display;
  display.startWrite();
  for (int top = 0; top < SCREEN; top += BAND_ROWS) {
    composeBand(top, screen, now);
    band.pushSprite(&display, 0, top);
    // The push hands the strip's buffer to a background (DMA) transfer and
    // returns at once. Wait for it, or the next strip is composed into the
    // buffer while it is still being sent.
    display.waitDMA();
  }
  display.endWrite();
  lastRenderTookMs = millis() - startMs;
}

void logFontCoverage() {
  // i-acute, Cyrillic ya, hiragana a, Devanagari a
  lgfx::FontMetrics metrics;
  const auto& font = fonts::efontJA_16_b;
  out::line("[UI] font: 00ED=%d 044F=%d 3042=%d 0905=%d", font.updateFontMetric(&metrics, 0x00ED),
            font.updateFontMetric(&metrics, 0x044F), font.updateFontMetric(&metrics, 0x3042),
            font.updateFontMetric(&metrics, 0x0905));
}

// Moves the art a step towards where it should be: leaning to a finger,
// drifting while playing, or centred. Marks the frame for redrawing when the
// art has moved by a quarter pixel.
void updateArtMotion(Screen screen, uint32_t now) {
  if (now - lastMotionMs < MOTION_STEP_MS) {
    return;
  }
  lastMotionMs = now;

  float targetX = 0.0f;
  float targetY = 0.0f;
  if (artMotion && screen == Screen::NowPlaying && artLoaded) {
    if (touching) {
      targetX = (touchX - CENTRE) * (static_cast<float>(MAX_SHIFT) / CENTRE);
      targetY = (touchY - CENTRE) * (static_cast<float>(MAX_SHIFT) / CENTRE);
    } else if (playing) {
      const float phaseX = static_cast<float>(now % DRIFT_PERIOD_X_MS) / DRIFT_PERIOD_X_MS;
      const float phaseY = static_cast<float>(now % DRIFT_PERIOD_Y_MS) / DRIFT_PERIOD_Y_MS;
      targetX = DRIFT_PIXELS * sinf(phaseX * 2.0f * PI);
      targetY = DRIFT_PIXELS * sinf(phaseY * 2.0f * PI + 1.3f);
    }
  }
  shiftX += (targetX - shiftX) * MOTION_EASE;
  shiftY += (targetY - shiftY) * MOTION_EASE;

  const int limit = MAX_SHIFT * STEPS_PER_PIXEL;
  int x = static_cast<int>(lroundf(shiftX * STEPS_PER_PIXEL));
  int y = static_cast<int>(lroundf(shiftY * STEPS_PER_PIXEL));
  x = x > limit ? limit : (x < -limit ? -limit : x);
  y = y > limit ? limit : (y < -limit ? -limit : y);
  if (x != drawnStepsX || y != drawnStepsY) {
    drawnStepsX = x;
    drawnStepsY = y;
    dirty = true;
  }
}

}  // namespace

bool begin() {
  artSprite.setPsram(false);
  artSprite.setColorDepth(16);
  artSpriteReady = artSprite.createSprite(SCREEN, SCREEN) != nullptr;

  band.setPsram(false);
  band.setColorDepth(16);
  bandReady = band.createSprite(SCREEN, BAND_ROWS) != nullptr;

  if (!bandReady) {
    auto& display = M5.Display;
    display.fillScreen(COLOUR_BLACK);
    display.setTextDatum(middle_center);
    display.setFont(&fonts::Font2);
    display.setTextColor(COLOUR_WHITE);
    display.drawString("Out of memory for the UI", CENTRE, CENTRE);
  }
  dirty = true;
  return artSpriteReady;
}

void logDiagnostics() {
  out::line("[UI] art=%d band=%d heap=%u largest=%u", artSpriteReady, bandReady,
            (unsigned)ESP.getFreeHeap(), (unsigned)ESP.getMaxAllocHeap());
  out::line("[UI] last frame took %lu ms", (unsigned long)lastRenderTookMs);
  logFontCoverage();
}

void linkAlive(uint32_t now) {
  linkSeen = true;
  lastFrameMs = now;
}

bool setArt(const uint8_t* jpeg, size_t length) {
  if (!artSpriteReady) {
    return false;
  }
  bool decoded = false;
  if (length > 0) {
    decoded = artSprite.drawJpg(jpeg, length, 0, 0);
  }
  if (!decoded) {
    // No artwork, or a JPEG that would not decode: a plain placeholder.
    artSprite.fillScreen(COLOUR_NO_ART);
    drawNoteIcon(artSprite, CENTRE, 92, COLOUR_RING_TRACK);
  }
  artLoaded = true;
  dirty = true;
  return decoded || length == 0;
}

void setAccent(bool fromArt, uint8_t red, uint8_t green, uint8_t blue) {
  const uint32_t colour = fromArt
                              ? (static_cast<uint32_t>(red) << 16) |
                                    (static_cast<uint32_t>(green) << 8) | blue
                              : COLOUR_ACCENT;
  if (colour != accent) {
    accent = colour;
    dirty = true;
  }
}

void setTrack(const String& title, const String& artist, bool nowPlaying, bool durationKnown,
              uint32_t duration, uint32_t elapsed, bool labelFollows, uint32_t now) {
  const bool sameTrack = !idle && title == trackTitle && artist == trackArtist;
  if (!sameTrack) {
    trackTitle = title;
    trackArtist = artist;
    if (bandReady) {
      titleFitted = fitted(title, &fonts::efontJA_16_b, TITLE_MAX_WIDTH);
      artistFitted = fitted(artist, &fonts::efontJA_14, ARTIST_MAX_WIDTH);
    }
    // The old label belongs to the old track.
    labelWidth = 0;
    labelHeight = 0;
    labelExpected = labelFollows;
    labelExpectedSinceMs = now;
    dirty = true;
  }
  if (nowPlaying != playing) {
    // Fix the position first: it is worked out differently when paused.
    elapsedAtSyncMs = elapsedMs(now);
    syncMs = now;
    playing = nowPlaying;
    dirty = true;
  }
  idle = false;
  hasDuration = durationKnown;
  durationMs = duration;
  // Just after a scrub click the Mac may still report the old position. Keep
  // the one shown here until it has had time to catch up.
  if (sameTrack && localSeek && now - localSeekMs < SEEK_HOLD_MS) {
    return;
  }
  localSeek = false;
  elapsedAtSyncMs = elapsed;
  syncMs = now;
}

bool setLabel(const uint8_t* payload, size_t length) {
  labelExpected = false;
  dirty = true;
  if (length == 0) {
    labelWidth = 0;
    labelHeight = 0;
    return true;
  }
  if (length < 2) {
    return false;
  }
  const int width = payload[0];
  const int height = payload[1];
  if (width == 0 || height == 0 || width > LABEL_MAX_WIDTH || height > LABEL_MAX_HEIGHT ||
      length != static_cast<size_t>(2 + width * height)) {
    labelWidth = 0;
    labelHeight = 0;
    return false;
  }
  memcpy(labelAlpha, payload + 2, width * height);
  labelWidth = width;
  labelHeight = height;
  return true;
}

void setIdle(const String& time, const String& suffix, const String& date) {
  if (!idle || time != idleTime || suffix != idleSuffix || date != idleDate) {
    idle = true;
    idleTime = time;
    idleSuffix = suffix;
    idleDate = date;
    dirty = true;
  }
}

void setVolume(int percent, bool isMuted) {
  const float value = percent < 0 ? -1.0f : static_cast<float>(percent > 100 ? 100 : percent);
  if (value != volume || isMuted != muted) {
    volume = value;
    muted = isMuted;
    if (volumeOverlay) {
      dirty = true;
    }
  }
}

void knobTurned(int direction, uint32_t now) {
  volumeDirection = direction;
  if (volume >= 0.0f) {
    // Best guess until the companion reports the real value.
    volume += direction * VOLUME_STEP;
    if (volume < 0.0f) {
      volume = 0.0f;
    }
    if (volume > 100.0f) {
      volume = 100.0f;
    }
    muted = false;  // macOS unmutes on a volume key
  }
  volumeOverlay = true;
  volumeShownMs = now;
  dirty = true;
}

bool canSeek(uint32_t now) {
  return currentScreen(now) == Screen::NowPlaying && hasDuration && durationMs > 0;
}

void seekBy(int seconds, uint32_t now) {
  if (!canSeek(now)) {
    return;
  }
  int64_t position = static_cast<int64_t>(elapsedMs(now)) + static_cast<int64_t>(seconds) * 1000;
  if (position < 0) {
    position = 0;
  }
  if (position > static_cast<int64_t>(durationMs)) {
    position = durationMs;
  }
  elapsedAtSyncMs = static_cast<uint32_t>(position);
  syncMs = now;
  localSeek = true;
  localSeekMs = now;
  dirty = true;
}

void setScrubMode(bool on) {
  if (on != scrubMode) {
    scrubMode = on;
    lastScrubSecond = -1;
    if (on) {
      volumeOverlay = false;
    }
    dirty = true;
  }
}

void skipTapped(int direction, uint32_t now) {
  skipDirection = direction;
  skipOverlay = true;
  skipShownMs = now;
  dirty = true;
}

void setShowTitle(bool show) {
  if (show != showTitle) {
    showTitle = show;
    dirty = true;
  }
}

void setArtMotion(bool enabled) { artMotion = enabled; }

void setTouch(bool isTouching, int x, int y) {
  touching = isTouching;
  if (isTouching) {
    touchX = x;
    touchY = y;
  }
}

bool isPlaying(uint32_t now) { return currentScreen(now) == Screen::NowPlaying && playing; }

void setScreenOn(bool on) {
  if (on && !screenOn) {
    // Nothing was drawn while the screen was off. Start clean.
    volumeOverlay = false;
    skipOverlay = false;
    dirty = true;
  }
  screenOn = on;
}

void tick(uint32_t now) {
  if (!bandReady || !screenOn) {
    return;
  }
  if (volumeOverlay && now - volumeShownMs >= VOLUME_SHOW_MS) {
    volumeOverlay = false;
    dirty = true;
  }
  if (scrubMode) {
    // The position on screen counts up while the track plays.
    const int second = static_cast<int>(elapsedMs(now) / 1000);
    if (second != lastScrubSecond) {
      lastScrubSecond = second;
      dirty = true;
    }
  }
  if (skipOverlay && now - skipShownMs >= SKIP_SHOW_MS) {
    skipOverlay = false;
    dirty = true;
  }
  if (labelExpected && now - labelExpectedSinceMs >= LABEL_WAIT_MS) {
    // The picture never came. Fall back to the built-in font.
    labelExpected = false;
    dirty = true;
  }

  const Screen screen = currentScreen(now);
  if (screen != lastScreen) {
    lastScreen = screen;
    dirty = true;
  }
  updateArtMotion(screen, now);
  if (screen == Screen::NowPlaying) {
    // Redraw when the ring has a degree more to show.
    const float p = progress(now);
    const int step = p < 0.0f ? -1 : static_cast<int>(p * 360.0f);
    if (step != lastRingStep) {
      lastRingStep = step;
      dirty = true;
    }
  }

  if (!dirty || now - lastDrawMs < MIN_FRAME_MS) {
    return;
  }
  render(screen, now);
  dirty = false;
  lastDrawMs = now;
}

bool capture(uint8_t scene, uint32_t now, bool (*sink)(const uint8_t* bytes, size_t length)) {
  if (!bandReady) {
    return false;
  }
  // Remember everything the scene changes, and put it back afterwards.
  const bool savedVolume = volumeOverlay;
  const bool savedScrub = scrubMode;
  const bool savedSkip = skipOverlay;
  const int savedSkipDirection = skipDirection;
  const int savedStepsX = drawnStepsX;
  const int savedStepsY = drawnStepsY;

  Screen screen = currentScreen(now);
  volumeOverlay = scene == SCENE_VOLUME;
  scrubMode = scene == SCENE_SEEK;
  skipOverlay = scene == SCENE_SKIP_NEXT;
  skipDirection = 1;
  drawnStepsX = 0;  // art centred, so every screenshot lines up
  drawnStepsY = 0;
  if (scene == SCENE_CONTROLS_ONLY) {
    screen = Screen::NoCompanion;
  }

  bool ok = true;
  for (int top = 0; top < SCREEN && ok; top += BAND_ROWS) {
    composeBand(top, screen, now);
    ok = sink(static_cast<const uint8_t*>(band.getBuffer()), SCREEN * BAND_ROWS * 2);
  }

  volumeOverlay = savedVolume;
  scrubMode = savedScrub;
  skipOverlay = savedSkip;
  skipDirection = savedSkipDirection;
  drawnStepsX = savedStepsX;
  drawnStepsY = savedStepsY;
  dirty = true;
  return ok;
}

}  // namespace ui

//! Draws the title and artist as a small picture, using the Mac's own fonts.
//!
//! The Dial's built-in font covers Latin, Greek, Cyrillic and Japanese. Text
//! drawn here can be in any script the Mac has a font for, with proper
//! shaping (joined letters in Devanagari or Arabic, for example). The picture
//! holds only opacity: the Dial blends it over the album art as white text.

use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap,
};

/// Size of the picture. Must not exceed the firmware's LABEL_MAX_WIDTH and
/// LABEL_MAX_HEIGHT (ui.cpp).
pub const LABEL_WIDTH: u32 = 176;
pub const LABEL_HEIGHT: u32 = 48;

/// The round screen is narrower at the artist's line than at the title's.
const TITLE_MAX_WIDTH: f32 = 168.0;
const ARTIST_MAX_WIDTH: f32 = 142.0;

const TITLE_SIZE: f32 = 17.0;
const ARTIST_SIZE: f32 = 14.0;
/// Each line gets a 24-pixel row: the title in the top half, the artist below.
const LINE_HEIGHT: f32 = 24.0;

/// The artist is drawn a little fainter than the title.
const TITLE_STRENGTH: u32 = 255;
const ARTIST_STRENGTH: u32 = 214;

/// The preferred typeface. Other scripts fall back to whatever font the Mac
/// has for them.
const FONT_FAMILY: &str = "Helvetica Neue";

pub struct Renderer {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Renderer {
    /// Loads the system's fonts. Takes a moment, so make one and keep it.
    pub fn new() -> Self {
        Self {
            fonts: FontSystem::new(),
            cache: SwashCache::new(),
        }
    }

    /// One opacity byte per pixel, LABEL_WIDTH by LABEL_HEIGHT, row by row.
    /// Text too long for its line ends in an ellipsis.
    pub fn label(&mut self, title: &str, artist: &str) -> Vec<u8> {
        let mut pixels = vec![0u8; (LABEL_WIDTH * LABEL_HEIGHT) as usize];
        self.draw_line(
            &mut pixels,
            title,
            TITLE_SIZE,
            Weight::BOLD,
            TITLE_MAX_WIDTH,
            0.0,
            TITLE_STRENGTH,
        );
        self.draw_line(
            &mut pixels,
            artist,
            ARTIST_SIZE,
            Weight::NORMAL,
            ARTIST_MAX_WIDTH,
            LINE_HEIGHT,
            ARTIST_STRENGTH,
        );
        pixels
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_line(
        &mut self,
        pixels: &mut [u8],
        text: &str,
        size: f32,
        weight: Weight,
        max_width: f32,
        top: f32,
        strength: u32,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, LINE_HEIGHT));
        buffer.set_wrap(Wrap::None);
        buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        buffer.set_size(Some(max_width), Some(LINE_HEIGHT));
        let attrs = Attrs::new().family(Family::Name(FONT_FAMILY)).weight(weight);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);

        // Centre the line in the picture. Right-to-left text is laid out
        // against the right edge of the line, so measure where the glyphs
        // actually are instead of assuming they start at zero.
        let (mut start, mut end) = (f32::MAX, f32::MIN);
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                start = start.min(glyph.x);
                end = end.max(glyph.x + glyph.w);
            }
        }
        if start > end {
            return;
        }
        let left = ((LABEL_WIDTH as f32 - (end - start)) / 2.0 - start).round() as i32;
        let top = top.round() as i32;

        buffer.draw(
            &mut self.fonts,
            &mut self.cache,
            Color::rgb(255, 255, 255),
            |x, y, width, height, color| {
                let opacity = (color.a() as u32 * strength / 255) as u8;
                if opacity == 0 {
                    return;
                }
                for row in 0..height as i32 {
                    for column in 0..width as i32 {
                        let px = left + x + column;
                        let py = top + y + row;
                        if (0..LABEL_WIDTH as i32).contains(&px)
                            && (0..LABEL_HEIGHT as i32).contains(&py)
                        {
                            let index = (py as u32 * LABEL_WIDTH + px as u32) as usize;
                            pixels[index] = pixels[index].max(opacity);
                        }
                    }
                }
            },
        );
    }
}

/// The label as a picture for checking by eye: white text on dark grey.
pub fn preview(alpha: &[u8]) -> image::RgbImage {
    image::RgbImage::from_fn(LABEL_WIDTH, LABEL_HEIGHT, |x, y| {
        let a = alpha[(y * LABEL_WIDTH + x) as usize] as u32;
        let level = (40 + a * (255 - 40) / 255) as u8;
        image::Rgb([level, level, level])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink(alpha: &[u8], rows: std::ops::Range<u32>) -> usize {
        rows.flat_map(|y| (0..LABEL_WIDTH).map(move |x| (x, y)))
            .filter(|&(x, y)| alpha[(y * LABEL_WIDTH + x) as usize] > 0)
            .count()
    }

    #[test]
    fn draws_both_lines_in_their_rows() {
        let mut renderer = Renderer::new();
        let alpha = renderer.label("Monsoon Static", "The Paper Lanterns");
        assert_eq!(alpha.len(), (LABEL_WIDTH * LABEL_HEIGHT) as usize);
        assert!(ink(&alpha, 0..24) > 50, "title drawn");
        assert!(ink(&alpha, 24..48) > 50, "artist drawn");
        // The artist is fainter than the title.
        assert_eq!(alpha[..(24 * LABEL_WIDTH) as usize].iter().max(), Some(&255));
        assert!(alpha[(24 * LABEL_WIDTH) as usize..].iter().max().unwrap() <= &214);
    }

    #[test]
    fn text_is_centred_in_either_direction() {
        let mut renderer = Renderer::new();
        // Latin runs left to right, Arabic right to left.
        for title in ["Monsoon", "\u{645}\u{637}\u{631} \u{627}\u{644}\u{635}\u{64A}\u{641}"] {
            let alpha = renderer.label(title, "");
            let columns: Vec<u32> = (0..LABEL_WIDTH)
                .filter(|&x| (0..LABEL_HEIGHT).any(|y| alpha[(y * LABEL_WIDTH + x) as usize] > 0))
                .collect();
            let (first, last) = (columns[0], columns[columns.len() - 1]);
            let (left_gap, right_gap) = (first as i32, (LABEL_WIDTH - 1 - last) as i32);
            assert!((left_gap - right_gap).abs() <= 4, "{title}: gaps {left_gap} and {right_gap}");
        }
    }

    #[test]
    fn empty_text_draws_nothing() {
        let mut renderer = Renderer::new();
        assert!(renderer.label("", "  ").iter().all(|&a| a == 0));
    }

    #[test]
    fn long_text_stays_inside_its_width() {
        let mut renderer = Renderer::new();
        let alpha = renderer.label(&"Very long title ".repeat(10), "");
        let margin = ((LABEL_WIDTH as f32 - TITLE_MAX_WIDTH) / 2.0) as u32;
        for y in 0..LABEL_HEIGHT {
            // One pixel of slack for a glyph's soft edge.
            for x in (0..margin.saturating_sub(1)).chain(LABEL_WIDTH - margin + 1..LABEL_WIDTH) {
                assert_eq!(alpha[(y * LABEL_WIDTH + x) as usize], 0, "ink at {x},{y}");
            }
        }
    }
}

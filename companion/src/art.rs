//! Prepares images for the Dial's 240x240 screen.

use anyhow::{bail, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, Rgb, RgbImage};

pub const SIZE: u32 = 240;

/// JPEG qualities to try, best first, until the result fits the Dial's buffer.
const QUALITIES: [u8; 5] = [85, 75, 65, 55, 45];

/// The sample cover from the design mockups: a sun over three bands.
pub fn test_image() -> RgbImage {
    let sky = Rgb([0x1E, 0x35, 0x57]);
    let sun = Rgb([0xF2, 0xB5, 0x44]);
    let bands = [
        Rgb([0xE7, 0x6F, 0x51]),
        Rgb([0xB5, 0x47, 0x3A]),
        Rgb([0x6E, 0x2A, 0x33]),
    ];
    RgbImage::from_fn(SIZE, SIZE, |x, y| {
        if y >= 132 {
            return bands[(((y - 132) / 36) as usize).min(2)];
        }
        let dx = x as f32 - 120.0;
        let dy = y as f32 - 93.0;
        if dx * dx + dy * dy <= 55.0 * 55.0 {
            sun
        } else {
            sky
        }
    })
}

/// Scales and centre-crops any image to a 240x240 square.
pub fn prepare(image: &DynamicImage) -> RgbImage {
    image
        .resize_to_fill(SIZE, SIZE, FilterType::Lanczos3)
        .to_rgb8()
}

/// Encodes as baseline JPEG, lowering quality until it fits in `max_bytes`.
/// Returns the bytes and the quality used. The Dial's decoder does not
/// support progressive JPEG. This encoder only writes baseline.
pub fn encode_jpeg(image: &RgbImage, max_bytes: usize) -> Result<(Vec<u8>, u8)> {
    for quality in QUALITIES {
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, quality).encode(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )?;
        if out.len() <= max_bytes {
            return Ok((out, quality));
        }
    }
    bail!("image does not fit in {max_bytes} bytes even at the lowest quality")
}

/// Picks a colour from the artwork for the Dial's progress ring: the most
/// prominent vivid hue, lightened enough to stand out against the dark ring
/// track. Returns None for artwork with no real colour (black and white, or
/// very dark), and the Dial then keeps its built-in colour.
pub fn accent_colour(image: &RgbImage) -> Option<[u8; 3]> {
    const HUE_BUCKETS: usize = 24;
    let mut weight = [0.0f32; HUE_BUCKETS];
    let mut hue_x = [0.0f32; HUE_BUCKETS];
    let mut hue_y = [0.0f32; HUE_BUCKETS];
    let mut saturation_sum = [0.0f32; HUE_BUCKETS];
    let mut samples = 0u32;

    for (x, y, pixel) in image.enumerate_pixels() {
        if x % 3 != 0 || y % 3 != 0 {
            continue;
        }
        samples += 1;
        let (hue, saturation, value) = rgb_to_hsv(pixel.0);
        if saturation < 0.25 || value < 0.2 {
            continue; // grey, or too dark to have a visible colour
        }
        let bucket = ((hue / 360.0 * HUE_BUCKETS as f32) as usize).min(HUE_BUCKETS - 1);
        let w = saturation * value;
        weight[bucket] += w;
        // Hues are angles, so they are averaged as directions.
        hue_x[bucket] += w * hue.to_radians().cos();
        hue_y[bucket] += w * hue.to_radians().sin();
        saturation_sum[bucket] += w * saturation;
    }

    let best = (0..HUE_BUCKETS).max_by(|a, b| weight[*a].total_cmp(&weight[*b]))?;
    // Ignore a colour that covers only a speck of the artwork.
    if samples == 0 || weight[best] < samples as f32 * 0.01 {
        return None;
    }
    let hue = hue_y[best].atan2(hue_x[best]).to_degrees().rem_euclid(360.0);
    let saturation = (saturation_sum[best] / weight[best]).clamp(0.45, 0.9);
    Some(hsl_to_rgb(hue, saturation, 0.68))
}

/// Hue in degrees (0 to 360), saturation and value from 0 to 1.
fn rgb_to_hsv([r, g, b]: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let saturation = if max == 0.0 { 0.0 } else { delta / max };
    (hue, saturation, max)
}

fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let second = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let lift = lightness - chroma / 2.0;
    [r, g, b].map(|channel| ((channel + lift) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// Draws the menu bar icon: a knob seen from above, with its position mark.
/// Returns RGBA pixels and the side length. macOS uses only the alpha channel
/// of a template icon and tints it to suit a light or dark menu bar.
pub fn menu_bar_icon() -> (Vec<u8>, u32) {
    const SIDE: u32 = 36; // shown at 18 points on a Retina menu bar
    const SUBSAMPLES: u32 = 4;
    let centre = SIDE as f32 / 2.0;
    let (ring_outer, ring_inner) = (15.0f32, 12.0f32);
    // The position mark: a dot inside the ring, towards the upper right.
    let (dot_x, dot_y, dot_radius) = (centre + 4.6, centre - 4.6, 3.0f32);

    let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let mut covered = 0;
            for sub_y in 0..SUBSAMPLES {
                for sub_x in 0..SUBSAMPLES {
                    let px = x as f32 + (sub_x as f32 + 0.5) / SUBSAMPLES as f32;
                    let py = y as f32 + (sub_y as f32 + 0.5) / SUBSAMPLES as f32;
                    let from_centre = ((px - centre).powi(2) + (py - centre).powi(2)).sqrt();
                    let from_dot = ((px - dot_x).powi(2) + (py - dot_y).powi(2)).sqrt();
                    let on_ring = from_centre <= ring_outer && from_centre >= ring_inner;
                    if on_ring || from_dot <= dot_radius {
                        covered += 1;
                    }
                }
            }
            let alpha = (covered * 255 / (SUBSAMPLES * SUBSAMPLES)) as u8;
            pixels.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    (pixels, SIDE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_follows_the_dominant_colour() {
        let red = RgbImage::from_pixel(60, 60, Rgb([200, 20, 20]));
        let [r, g, b] = accent_colour(&red).unwrap();
        assert!(r > 200 && r > g + 60 && r > b + 60, "light red, got {r},{g},{b}");

        // Mostly grey with a blue patch: the blue wins, the grey is ignored.
        let mut mixed = RgbImage::from_pixel(60, 60, Rgb([90, 90, 90]));
        for y in 0..30 {
            for x in 0..30 {
                mixed.put_pixel(x, y, Rgb([20, 40, 200]));
            }
        }
        let [r, g, b] = accent_colour(&mixed).unwrap();
        assert!(b > r + 40 && b > g + 20, "blue, got {r},{g},{b}");
    }

    #[test]
    fn accent_is_none_without_colour() {
        assert_eq!(accent_colour(&RgbImage::from_pixel(60, 60, Rgb([128, 128, 128]))), None);
        assert_eq!(accent_colour(&RgbImage::from_pixel(60, 60, Rgb([10, 0, 0]))), None);
    }

    #[test]
    fn accent_is_light_enough_to_read() {
        let dark_blue = RgbImage::from_pixel(60, 60, Rgb([10, 20, 120]));
        let [r, g, b] = accent_colour(&dark_blue).unwrap();
        let luma = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
        assert!(luma > 110.0, "luma {luma} from {r},{g},{b}");
    }

    #[test]
    fn menu_bar_icon_is_a_ring_with_a_clear_centre() {
        let (pixels, side) = menu_bar_icon();
        assert_eq!(pixels.len() as u32, side * side * 4);
        let alpha = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];
        assert_eq!(alpha(0, 0), 0, "corner is empty");
        assert_eq!(alpha(side / 2, side / 2), 0, "centre is empty");
        assert_eq!(alpha(side / 2, 4), 255, "top of the ring is solid");
    }

    #[test]
    fn test_image_fits_the_buffer() {
        let (jpeg, _) = encode_jpeg(&test_image(), crate::protocol::MAX_PAYLOAD).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "starts with the JPEG marker");
        assert!(jpeg.len() < crate::protocol::MAX_PAYLOAD);
    }

    #[test]
    fn prepare_makes_a_square() {
        let wide = DynamicImage::new_rgb8(800, 300);
        let out = prepare(&wide);
        assert_eq!((out.width(), out.height()), (SIZE, SIZE));
    }
}

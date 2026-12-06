//! Screenshots of the Dial's screen, taken over the serial link. Used for the
//! documentation and for checking the screens without looking at the device.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use image::{Rgb, RgbImage, Rgba, RgbaImage};

use crate::config::Config;
use crate::dial::Dial;
use crate::text::Renderer;
use crate::{art, engine, protocol};

const SIDE: u32 = 240;
/// A screenshot is about 3000 short lines. Allow plenty of time.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(30);

/// Asks the Dial for a picture of one scene.
pub fn capture(dial: &mut Dial, scene: u8) -> Result<RgbImage> {
    dial.send(&protocol::encode(protocol::MSG_SCREENSHOT, &[scene]))?;
    let reply = dial.wait_reply(CAPTURE_TIMEOUT)?;
    if !reply.starts_with("@ACK") || !reply.split_whitespace().any(|field| field == "ok=1") {
        bail!("the Dial could not take the screenshot: {reply}");
    }

    let mut bytes = Vec::with_capacity((SIDE * SIDE * 2) as usize);
    while let Some(event) = dial.take_event() {
        if let Some(encoded) = event.strip_prefix("@EVT shot ") {
            bytes.extend(decode_base64(encoded.trim()).context("bad screenshot data")?);
        }
    }
    if bytes.len() != (SIDE * SIDE * 2) as usize {
        bail!("screenshot is {} bytes, expected {}", bytes.len(), SIDE * SIDE * 2);
    }
    // 16-bit pixels, high byte first: 5 bits red, 6 green, 5 blue.
    Ok(RgbImage::from_fn(SIDE, SIDE, |x, y| {
        let index = ((y * SIDE + x) * 2) as usize;
        let pixel = u16::from_be_bytes([bytes[index], bytes[index + 1]]);
        let red = ((pixel >> 11) & 0x1F) as u32;
        let green = ((pixel >> 5) & 0x3F) as u32;
        let blue = (pixel & 0x1F) as u32;
        Rgb([
            (red * 255 / 31) as u8,
            (green * 255 / 63) as u8,
            (blue * 255 / 31) as u8,
        ])
    }))
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a') as u32 + 26),
            b'0'..=b'9' => Some((c - b'0') as u32 + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for group in bytes.chunks(4) {
        let padding = group.iter().rev().take_while(|&&c| c == b'=').count();
        let mut word = 0u32;
        for &c in &group[..4 - padding] {
            word = (word << 6) | value(c)?;
        }
        word <<= 6 * padding as u32;
        let decoded = [(word >> 16) as u8, (word >> 8) as u8, word as u8];
        out.extend_from_slice(&decoded[..3 - padding]);
    }
    Some(out)
}

/// The screenshot as it looks on the device: a round screen inside a dark
/// bezel, at twice the size, on a transparent background.
pub fn framed(screen: &RgbImage) -> RgbaImage {
    const SCALE: u32 = 2;
    const BEZEL: u32 = 26; // pixels of bezel around the screen, before scaling
    let side = (SIDE + 2 * BEZEL) * SCALE;
    let centre = side as f32 / 2.0;
    let screen_radius = (SIDE * SCALE) as f32 / 2.0;
    let bezel_radius = centre;

    RgbaImage::from_fn(side, side, |x, y| {
        let dx = x as f32 + 0.5 - centre;
        let dy = y as f32 + 0.5 - centre;
        let distance = (dx * dx + dy * dy).sqrt();
        if distance <= screen_radius {
            let sx = ((x - BEZEL * SCALE) / SCALE).min(SIDE - 1);
            let sy = ((y - BEZEL * SCALE) / SCALE).min(SIDE - 1);
            let Rgb([r, g, b]) = *screen.get_pixel(sx, sy);
            Rgba([r, g, b, 255])
        } else if distance <= bezel_radius {
            // A thin lighter ring halfway out suggests the knob's edge.
            let ring = (distance - (screen_radius + bezel_radius) / 2.0).abs() < 1.5;
            let level = if ring { 58 } else { 28 };
            let alpha = ((bezel_radius - distance).clamp(0.0, 1.0) * 255.0) as u8;
            Rgba([level, level, level + 2, alpha])
        } else {
            Rgba([0, 0, 0, 0])
        }
    })
}

/// Puts a made-up track on the Dial and saves a picture of every screen into
/// `folder`. The music app is not involved, so the pictures are the same
/// every time and show no real album cover.
pub fn save_demo_set(dial: &mut Dial, folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut renderer = Renderer::new();
    let config = Config::default();
    let (title, artist) = ("Monsoon Static", "The Paper Lanterns");

    let track = |playing: bool| {
        protocol::track_payload(title, artist, playing, Some(240_000), 91_000, true)
    };
    let save = |dial: &mut Dial, scene: u8, name: &str| -> Result<()> {
        let started = Instant::now();
        let picture = framed(&capture(dial, scene)?);
        let path = folder.join(name);
        picture.save(&path).with_context(|| format!("could not write {}", path.display()))?;
        println!("{name} ({} ms)", started.elapsed().as_millis());
        Ok(())
    };

    engine::send_frame(dial, protocol::MSG_SETTINGS, &config.payload())?;
    engine::send_art(dial, &art::test_image())?;
    engine::send_frame(dial, protocol::MSG_TRACK, &track(true))?;
    engine::send_label(dial, &mut renderer, title, artist)?;
    engine::send_frame(dial, protocol::MSG_VOLUME, &protocol::volume_payload(Some(60), false))?;

    save(dial, protocol::SCENE_CURRENT, "now-playing.png")?;
    save(dial, protocol::SCENE_VOLUME, "volume.png")?;
    save(dial, protocol::SCENE_SEEK, "scrub.png")?;
    save(dial, protocol::SCENE_SKIP_NEXT, "skip.png")?;

    let art_only = Config {
        show_title: false,
        ..config.clone()
    };
    engine::send_frame(dial, protocol::MSG_SETTINGS, &art_only.payload())?;
    save(dial, protocol::SCENE_CURRENT, "art-only.png")?;
    engine::send_frame(dial, protocol::MSG_SETTINGS, &config.payload())?;

    engine::send_frame(dial, protocol::MSG_TRACK, &track(false))?;
    save(dial, protocol::SCENE_CURRENT, "paused.png")?;

    let clock = protocol::idle_payload("20:21", "", "Sun 6 Dec");
    engine::send_frame(dial, protocol::MSG_IDLE, &clock)?;
    save(dial, protocol::SCENE_CURRENT, "clock.png")?;
    engine::send_frame(dial, protocol::MSG_IDLE, &[])?;
    save(dial, protocol::SCENE_CURRENT, "nothing-playing.png")?;

    save(dial, protocol::SCENE_CONTROLS_ONLY, "controls-only.png")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip_cases() {
        assert_eq!(decode_base64("TWFu"), Some(b"Man".to_vec()));
        assert_eq!(decode_base64("TWE="), Some(b"Ma".to_vec()));
        assert_eq!(decode_base64("TQ=="), Some(b"M".to_vec()));
        assert_eq!(decode_base64("AAEC/v8="), Some(vec![0, 1, 2, 254, 255]));
        assert_eq!(decode_base64("TWF"), None);
        assert_eq!(decode_base64("TW!u"), None);
    }

    #[test]
    fn framed_picture_is_round_with_clear_corners() {
        let screen = RgbImage::from_pixel(SIDE, SIDE, Rgb([200, 10, 10]));
        let picture = framed(&screen);
        assert_eq!(picture.width(), 584);
        assert_eq!(picture.get_pixel(0, 0).0[3], 0, "corner is transparent");
        assert_eq!(picture.get_pixel(292, 292).0, [200, 10, 10, 255], "centre is the screen");
        assert_eq!(picture.get_pixel(292, 10).0[3], 255, "top is bezel");
    }
}

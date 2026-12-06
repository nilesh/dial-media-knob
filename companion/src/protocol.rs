//! Wire format for frames sent to the Dial. Defined in docs/protocol.md.
//! Keep this file, the firmware's hostlink.h and that document in step.

pub const VERSION: u8 = 4;
pub const MAX_PAYLOAD: usize = 40 * 1024;

pub const MSG_HELLO: u8 = 0x01;
pub const MSG_ART: u8 = 0x02;
pub const MSG_TRACK: u8 = 0x03;
pub const MSG_VOLUME: u8 = 0x04;
pub const MSG_IDLE: u8 = 0x05;
pub const MSG_SETTINGS: u8 = 0x06;
pub const MSG_ACCENT: u8 = 0x07;
pub const MSG_LABEL: u8 = 0x08;
pub const MSG_SCREENSHOT: u8 = 0x09;

/// Scenes for MSG_SCREENSHOT. See ui.h in the firmware.
pub const SCENE_CURRENT: u8 = 0;
pub const SCENE_VOLUME: u8 = 1;
pub const SCENE_SKIP_NEXT: u8 = 2;
pub const SCENE_SEEK: u8 = 3;
pub const SCENE_CONTROLS_ONLY: u8 = 4;

/// Longest title or artist sent, in UTF-8 bytes. The Dial shortens further to
/// fit its screen.
pub const MAX_TEXT_BYTES: usize = 96;

const TRACK_FLAG_PLAYING: u8 = 0x01;
const TRACK_FLAG_HAS_DURATION: u8 = 0x02;
const TRACK_FLAG_LABEL_FOLLOWS: u8 = 0x04;
const VOLUME_UNKNOWN: u8 = 255;
const VOLUME_FLAG_MUTED: u8 = 0x01;
const SETTINGS_FLAG_SHOW_TITLE: u8 = 0x01;
const SETTINGS_FLAG_ART_MOTION: u8 = 0x02;

const MAGIC: &[u8; 2] = b"DK";

/// Builds one frame: magic, version, type, length, payload, CRC-32.
/// The CRC covers everything after the magic and before the CRC itself.
pub fn encode(msg_type: u8, payload: &[u8]) -> Vec<u8> {
    assert!(payload.len() <= MAX_PAYLOAD, "payload over MAX_PAYLOAD");
    let mut frame = Vec::with_capacity(payload.len() + 12);
    frame.extend_from_slice(MAGIC);
    frame.push(VERSION);
    frame.push(msg_type);
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    let crc = crc32fast::hash(&frame[MAGIC.len()..]);
    frame.extend_from_slice(&crc.to_le_bytes());
    frame
}

/// Cuts a string to at most `max_bytes` without splitting a character.
fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// TRACK payload: flags, duration ms, elapsed ms, then title and artist, each
/// as a length byte followed by UTF-8.
pub fn track_payload(
    title: &str,
    artist: &str,
    playing: bool,
    duration_ms: Option<u32>,
    elapsed_ms: u32,
    label_follows: bool,
) -> Vec<u8> {
    let title = truncate_utf8(title, MAX_TEXT_BYTES);
    let artist = truncate_utf8(artist, MAX_TEXT_BYTES);
    let mut flags = 0;
    if playing {
        flags |= TRACK_FLAG_PLAYING;
    }
    if duration_ms.is_some() {
        flags |= TRACK_FLAG_HAS_DURATION;
    }
    if label_follows {
        flags |= TRACK_FLAG_LABEL_FOLLOWS;
    }
    let mut payload = Vec::with_capacity(11 + title.len() + artist.len());
    payload.push(flags);
    payload.extend_from_slice(&duration_ms.unwrap_or(0).to_le_bytes());
    payload.extend_from_slice(&elapsed_ms.to_le_bytes());
    payload.push(title.len() as u8);
    payload.extend_from_slice(title.as_bytes());
    payload.push(artist.len() as u8);
    payload.extend_from_slice(artist.as_bytes());
    payload
}

/// IDLE payload with a clock: three strings, each as a length byte followed by
/// UTF-8. An empty payload means "nothing playing" with no clock.
pub fn idle_payload(time: &str, suffix: &str, date: &str) -> Vec<u8> {
    let mut payload = Vec::new();
    for text in [time, suffix, date] {
        let text = truncate_utf8(text, 32);
        payload.push(text.len() as u8);
        payload.extend_from_slice(text.as_bytes());
    }
    payload
}

/// LABEL payload: width, height, then one opacity byte per pixel.
pub fn label_payload(width: u32, height: u32, alpha: &[u8]) -> Vec<u8> {
    assert_eq!(alpha.len() as u32, width * height);
    let mut payload = Vec::with_capacity(alpha.len() + 2);
    payload.push(width as u8);
    payload.push(height as u8);
    payload.extend_from_slice(alpha);
    payload
}

/// VOLUME payload: percent (0 to 100, or 255 for unknown), then flags.
pub fn volume_payload(percent: Option<u8>, muted: bool) -> Vec<u8> {
    vec![
        percent.map_or(VOLUME_UNKNOWN, |p| p.min(100)),
        if muted { VOLUME_FLAG_MUTED } else { 0 },
    ]
}

/// SETTINGS payload: brightness (0 to 255), beep volume (0 is off), flags,
/// then the screen-off time in seconds (0 is never).
pub fn settings_payload(
    brightness: u8,
    beep_volume: u8,
    show_title: bool,
    art_motion: bool,
    screen_off_seconds: u16,
) -> Vec<u8> {
    let mut flags = 0;
    if show_title {
        flags |= SETTINGS_FLAG_SHOW_TITLE;
    }
    if art_motion {
        flags |= SETTINGS_FLAG_ART_MOTION;
    }
    let mut payload = vec![brightness, beep_volume, flags];
    payload.extend_from_slice(&screen_off_seconds.to_le_bytes());
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_payload_layout() {
        assert_eq!(settings_payload(100, 48, true, true, 300), vec![100, 48, 3, 0x2C, 0x01]);
        assert_eq!(settings_payload(100, 48, true, false, 300), vec![100, 48, 1, 0x2C, 0x01]);
        assert_eq!(settings_payload(40, 0, false, false, 0), vec![40, 0, 0, 0, 0]);
    }

    #[test]
    fn hello_frame_layout() {
        let frame = encode(MSG_HELLO, &[]);
        assert_eq!(&frame[..8], &[b'D', b'K', VERSION, 0x01, 0, 0, 0, 0]);
        assert_eq!(frame.len(), 12);
        // CRC-32 of version, type and the four length bytes, little-endian on the wire.
        let crc = crc32fast::hash(&[VERSION, 1, 0, 0, 0, 0]);
        assert_eq!(&frame[8..], &crc.to_le_bytes());
    }

    #[test]
    fn crc_is_the_standard_one() {
        // Published check value for CRC-32/ISO-HDLC. The firmware's table-driven
        // implementation must produce the same.
        assert_eq!(crc32fast::hash(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn length_is_little_endian() {
        let frame = encode(MSG_ART, &[0xAA; 0x0102]);
        assert_eq!(&frame[4..8], &[0x02, 0x01, 0x00, 0x00]);
        assert_eq!(frame.len(), 8 + 0x0102 + 4);
    }

    #[test]
    fn track_payload_layout() {
        let payload = track_payload("Ab", "C", true, Some(0x0102_0304), 5, false);
        assert_eq!(
            payload,
            vec![0x03, 0x04, 0x03, 0x02, 0x01, 5, 0, 0, 0, 2, b'A', b'b', 1, b'C']
        );
        let unknown_length = track_payload("", "", false, None, 0, true);
        assert_eq!(unknown_length, vec![0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn long_text_is_cut_on_a_character_boundary() {
        // 40 three-byte characters is 120 bytes. The cut must land on a boundary.
        let title = "\u{0905}".repeat(40);
        let payload = track_payload(&title, "", false, None, 0, false);
        let length = payload[9] as usize;
        assert_eq!(length, 96);
        assert!(std::str::from_utf8(&payload[10..10 + length]).is_ok());
    }

    #[test]
    fn idle_and_label_payload_layout() {
        assert_eq!(
            idle_payload("8:21", "PM", "Sun"),
            vec![4, b'8', b':', b'2', b'1', 2, b'P', b'M', 3, b'S', b'u', b'n']
        );
        assert_eq!(label_payload(2, 1, &[7, 9]), vec![2, 1, 7, 9]);
    }

    #[test]
    fn volume_payload_layout() {
        assert_eq!(volume_payload(Some(60), false), vec![60, 0]);
        assert_eq!(volume_payload(Some(130), true), vec![100, 1]);
        assert_eq!(volume_payload(None, false), vec![255, 0]);
    }
}

//! The time and date shown on the Dial when nothing is playing.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockStyle {
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "12h")]
    TwelveHour,
    #[serde(rename = "24h")]
    TwentyFourHour,
}

impl ClockStyle {
    pub const ALL: [ClockStyle; 3] = [
        ClockStyle::Off,
        ClockStyle::TwelveHour,
        ClockStyle::TwentyFourHour,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ClockStyle::Off => "Off",
            ClockStyle::TwelveHour => "12-Hour",
            ClockStyle::TwentyFourHour => "24-Hour",
        }
    }
}

/// What the Dial shows: for example "8:21", "PM", "Sun 6 Dec".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClockText {
    pub time: String,
    pub suffix: String,
    pub date: String,
}

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The clock text for a moment given as calendar fields. Returns None when the
/// clock is off.
pub fn format(
    style: ClockStyle,
    hour: u32,
    minute: u32,
    weekday: usize,
    day: u32,
    month: usize,
) -> Option<ClockText> {
    let (time, suffix) = match style {
        ClockStyle::Off => return None,
        ClockStyle::TwentyFourHour => (format!("{hour:02}:{minute:02}"), String::new()),
        ClockStyle::TwelveHour => {
            let shown = match hour % 12 {
                0 => 12,
                h => h,
            };
            let suffix = if hour < 12 { "AM" } else { "PM" };
            (format!("{shown}:{minute:02}"), suffix.to_string())
        }
    };
    Some(ClockText {
        time,
        suffix,
        date: format!("{} {day} {}", WEEKDAYS[weekday % 7], MONTHS[month % 12]),
    })
}

/// The clock text for the current local time.
pub fn now(style: ClockStyle) -> Option<ClockText> {
    // SAFETY: `time` and `localtime_r` are given valid pointers to local
    // storage.
    let parts = unsafe {
        let seconds = libc::time(std::ptr::null_mut());
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut parts);
        parts
    };
    format(
        style,
        parts.tm_hour as u32,
        parts.tm_min as u32,
        parts.tm_wday as usize,
        parts.tm_mday as u32,
        parts.tm_mon as usize,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twenty_four_hour() {
        let text = format(ClockStyle::TwentyFourHour, 20, 5, 0, 6, 11).unwrap();
        assert_eq!((text.time.as_str(), text.suffix.as_str()), ("20:05", ""));
        assert_eq!(text.date, "Sun 6 Dec");
    }

    #[test]
    fn twelve_hour_edges() {
        let at = |hour| format(ClockStyle::TwelveHour, hour, 7, 3, 1, 0).unwrap();
        assert_eq!((at(0).time.as_str(), at(0).suffix.as_str()), ("12:07", "AM"));
        assert_eq!((at(9).time.as_str(), at(9).suffix.as_str()), ("9:07", "AM"));
        assert_eq!((at(12).time.as_str(), at(12).suffix.as_str()), ("12:07", "PM"));
        assert_eq!((at(23).time.as_str(), at(23).suffix.as_str()), ("11:07", "PM"));
        assert_eq!(at(0).date, "Wed 1 Jan");
    }

    #[test]
    fn off_gives_nothing() {
        assert_eq!(format(ClockStyle::Off, 1, 2, 3, 4, 5), None);
    }
}

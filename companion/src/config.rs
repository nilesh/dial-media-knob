//! The app's settings: a small TOML file, edited through the menu.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::clock::ClockStyle;
use crate::{log, paths, protocol};

/// The choices offered for "screen off when idle", in minutes. 0 is never.
pub const SCREEN_OFF_CHOICES: [u16; 4] = [0, 1, 5, 15];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Brightness {
    Low,
    Medium,
    High,
}

impl Brightness {
    pub const ALL: [Brightness; 3] = [Brightness::Low, Brightness::Medium, Brightness::High];

    pub fn label(self) -> &'static str {
        match self {
            Brightness::Low => "Low",
            Brightness::Medium => "Medium",
            Brightness::High => "High",
        }
    }

    /// The Dial's backlight level, 0 to 255.
    fn backlight(self) -> u8 {
        match self {
            Brightness::Low => 40,
            Brightness::Medium => 100,
            Brightness::High => 220,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Beeps {
    Off,
    Soft,
    Loud,
}

impl Beeps {
    pub const ALL: [Beeps; 3] = [Beeps::Off, Beeps::Soft, Beeps::Loud];

    pub fn label(self) -> &'static str {
        match self {
            Beeps::Off => "Off",
            Beeps::Soft => "Soft",
            Beeps::Loud => "Loud",
        }
    }

    /// The Dial's buzzer volume. Loudness rises with the square of this.
    fn volume(self) -> u8 {
        match self {
            Beeps::Off => 0,
            Beeps::Soft => 48,
            Beeps::Loud => 110,
        }
    }
}

/// Every field has a default, so an older or partly written file still loads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub brightness: Brightness,
    pub beeps: Beeps,
    /// Turn the Dial's screen off after this many minutes with nothing
    /// playing and the controls untouched. 0 is never.
    pub screen_off_minutes: u16,
    /// Show the title and artist over the album art.
    pub show_title: bool,
    /// Let the album art drift slowly while playing and lean towards a touch.
    pub art_motion: bool,
    /// The clock shown when nothing is playing: "off", "12h" or "24h".
    pub clock: ClockStyle,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            brightness: Brightness::Medium,
            beeps: Beeps::Soft,
            screen_off_minutes: 5,
            show_title: true,
            art_motion: true,
            clock: ClockStyle::TwentyFourHour,
        }
    }
}

const FILE_HEADER: &str = "\
# Dial Media Knob settings. The app's menu changes this file.
# If you edit it by hand, quit the app first and start it again afterwards.
#   brightness: \"low\", \"medium\" or \"high\"
#   beeps: \"off\", \"soft\" or \"loud\"
#   screen_off_minutes: 0 means never
#   clock: \"off\", \"12h\" or \"24h\"
";

impl Config {
    /// Loads the settings file. A missing file gives the defaults. So does a
    /// file that cannot be read, with a line in the log saying why.
    pub fn load() -> Self {
        Self::load_from(&paths::config_file())
    }

    fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => match toml::from_str(&text) {
                Ok(config) => config,
                Err(error) => {
                    log!("settings file ignored, using defaults: {error}");
                    Self::default()
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                log!("settings file could not be read, using defaults: {error}");
                Self::default()
            }
        }
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&paths::config_file())
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let body = toml::to_string(self).map_err(io::Error::other)?;
        std::fs::write(path, format!("{FILE_HEADER}\n{body}"))
    }

    /// The SETTINGS message for the Dial.
    pub fn payload(&self) -> Vec<u8> {
        protocol::settings_payload(
            self.brightness.backlight(),
            self.beeps.volume(),
            self.show_title,
            self.art_motion,
            self.screen_off_minutes.saturating_mul(60),
        )
    }
}

/// The menu's wording for a screen-off choice.
pub fn screen_off_label(minutes: u16) -> String {
    match minutes {
        0 => "Never".to_string(),
        1 => "After 1 Minute".to_string(),
        n => format!("After {n} Minutes"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_load_back_the_same() {
        let path = std::env::temp_dir().join(format!("dial-config-test-{}.toml", std::process::id()));
        let config = Config {
            brightness: Brightness::High,
            beeps: Beeps::Off,
            screen_off_minutes: 15,
            show_title: false,
            art_motion: false,
            clock: ClockStyle::TwelveHour,
        };
        config.save_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# Dial Media Knob settings"));
        assert!(text.contains("brightness = \"high\""));
        assert!(text.contains("clock = \"12h\""));
        assert_eq!(Config::load_from(&path), config);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn missing_keys_take_their_defaults() {
        let config: Config = toml::from_str("beeps = \"loud\"").unwrap();
        assert_eq!(
            config,
            Config {
                beeps: Beeps::Loud,
                ..Config::default()
            }
        );
    }

    #[test]
    fn default_payload_matches_the_firmware_defaults() {
        // brightness 100, beep volume 48, show title and art motion, 300 s
        assert_eq!(Config::default().payload(), vec![100, 48, 3, 0x2C, 0x01]);
    }

    #[test]
    fn screen_off_labels() {
        assert_eq!(screen_off_label(0), "Never");
        assert_eq!(screen_off_label(1), "After 1 Minute");
        assert_eq!(screen_off_label(15), "After 15 Minutes");
    }
}

//! Where the app keeps its files.

use std::path::PathBuf;

pub const APP_NAME: &str = "Dial Media Knob";
/// Also the name of the LaunchAgent that starts the app at login.
pub const BUNDLE_ID: &str = "com.github.nilesh.dial-media-knob";

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into()))
}

/// Settings and the single-instance lock.
pub fn support_dir() -> PathBuf {
    home().join("Library/Application Support").join(APP_NAME)
}

pub fn log_file() -> PathBuf {
    home().join("Library/Logs").join(format!("{APP_NAME}.log"))
}

pub fn launch_agent_file() -> PathBuf {
    home()
        .join("Library/LaunchAgents")
        .join(format!("{BUNDLE_ID}.plist"))
}

pub fn config_file() -> PathBuf {
    support_dir().join("config.toml")
}

pub fn lock_file() -> PathBuf {
    support_dir().join("instance.lock")
}

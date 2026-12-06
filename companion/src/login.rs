//! Launch at login, through a LaunchAgent in ~/Library/LaunchAgents.
//!
//! macOS loads every file in that folder when the user logs in. This needs no
//! Apple developer certificate, unlike the newer login-item API. The file
//! stores the app's path, so the setting must be switched off and on again if
//! the app is moved.

use std::path::Path;

use crate::paths;

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The LaunchAgent file's content for an app at `executable`.
pub fn plist(executable: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{label}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{program}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#,
        label = paths::BUNDLE_ID,
        program = xml_escape(&executable.to_string_lossy()),
    )
}

/// True if the LaunchAgent exists and points at this copy of the app.
pub fn is_enabled(executable: &Path) -> bool {
    std::fs::read_to_string(paths::launch_agent_file())
        .map(|content| content == plist(executable))
        .unwrap_or(false)
}

/// Adds or removes the LaunchAgent. It takes effect at the next login. The
/// running app is left alone either way.
pub fn set_enabled(enabled: bool, executable: &Path) -> std::io::Result<()> {
    let file = paths::launch_agent_file();
    if enabled {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, plist(executable))
    } else {
        match std::fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_names_the_program_and_escapes_it() {
        let text = plist(Path::new("/Users/a&b/Apps/Dial Media Knob.app/Contents/MacOS/dial-companion"));
        assert!(text.contains(
            "<string>/Users/a&amp;b/Apps/Dial Media Knob.app/Contents/MacOS/dial-companion</string>"
        ));
        assert!(text.contains(&format!("<string>{}</string>", paths::BUNDLE_ID)));
        assert!(text.contains("<key>RunAtLoad</key>\n    <true/>"));
    }
}

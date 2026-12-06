//! Reads the Mac's output volume.

/// The Mac's output volume. `percent` is None for outputs with no software
/// volume, such as some HDMI and USB audio devices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume {
    pub percent: Option<u8>,
    pub muted: bool,
}

/// Parses the text AppleScript returns for `get volume settings`, for example
/// `output volume:50, input volume:75, alert volume:100, output muted:false`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse(settings: &str) -> Option<Volume> {
    let mut percent = None;
    let mut muted = None;
    for field in settings.trim().split(", ") {
        let (key, value) = field.split_once(':')?;
        match key {
            "output volume" => percent = value.parse::<u8>().ok(),
            "output muted" => muted = Some(value == "true"),
            _ => {}
        }
    }
    Some(Volume {
        percent,
        muted: muted?,
    })
}

/// Asks macOS for the current volume. Takes a few tens of milliseconds, so
/// call it only when the volume is likely to have changed.
#[cfg(target_os = "macos")]
pub fn read() -> Option<Volume> {
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", "get volume settings"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(target_os = "macos"))]
pub fn read() -> Option<Volume> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_normal_output() {
        let text = "output volume:50, input volume:75, alert volume:100, output muted:false\n";
        assert_eq!(
            parse(text),
            Some(Volume {
                percent: Some(50),
                muted: false
            })
        );
    }

    #[test]
    fn parses_muted_and_missing_volume() {
        let text = "output volume:missing value, input volume:missing value, alert volume:100, output muted:true";
        assert_eq!(
            parse(text),
            Some(Volume {
                percent: None,
                muted: true
            })
        );
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse("not volume settings"), None);
    }
}

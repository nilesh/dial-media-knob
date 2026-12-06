//! Log output. The command-line tools print to the terminal. The menu bar app
//! writes to a file with timestamps, kept to a bounded size.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// When the log file passes this size it is renamed to `<name>.1` (replacing
/// any older one) and a new file is started.
const MAX_BYTES: u64 = 1024 * 1024;

enum Sink {
    Terminal,
    File {
        file: File,
        path: PathBuf,
        written: u64,
    },
}

static SINK: Mutex<Sink> = Mutex::new(Sink::Terminal);

/// Sends all further log lines to a file instead of the terminal.
pub fn use_file(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let written = file.metadata()?.len();
    *SINK.lock().unwrap() = Sink::File {
        file,
        path: path.to_path_buf(),
        written,
    };
    Ok(())
}

pub fn line(text: &str) {
    let mut sink = SINK.lock().unwrap();
    match &mut *sink {
        Sink::Terminal => println!("{text}"),
        Sink::File {
            file,
            path,
            written,
        } => {
            if *written > MAX_BYTES {
                let mut old = path.clone().into_os_string();
                old.push(".1");
                let _ = std::fs::rename(&*path, old);
                if let Ok(fresh) = OpenOptions::new().create(true).append(true).open(&*path) {
                    *file = fresh;
                    *written = 0;
                }
            }
            let entry = format!("{} {text}\n", timestamp());
            if file.write_all(entry.as_bytes()).is_ok() {
                *written += entry.len() as u64;
            }
        }
    }
}

/// Local time as `2026-12-06 18:50:12`.
fn timestamp() -> String {
    let mut buffer = [0u8; 32];
    // SAFETY: `time`, `localtime_r` and `strftime` are given valid pointers to
    // local storage, and `strftime` is told the buffer's real length.
    let length = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut parts);
        libc::strftime(
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            c"%Y-%m-%d %H:%M:%S".as_ptr(),
            &parts,
        )
    };
    String::from_utf8_lossy(&buffer[..length]).into_owned()
}

/// Logs one line, formatted like `println!`.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::logger::line(&format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_has_the_expected_shape() {
        let stamp = timestamp();
        assert_eq!(stamp.len(), 19, "{stamp}");
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[13..14], ":");
    }
}

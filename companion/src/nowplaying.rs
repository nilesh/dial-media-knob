//! Reads what is playing on the Mac: track details and artwork.
//!
//! macOS has no public API for another app's "now playing" data. This uses the
//! media-remote crate, which runs a small helper through /usr/bin/perl to reach
//! Apple's private MediaRemote framework. A macOS update could break it. If
//! that happens, this module is the only place that needs to change.

/// One reading of the Mac's now-playing state.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    /// Track length in seconds, if the app reports it.
    pub duration: Option<f64>,
    /// Position in seconds at the moment the app last reported it.
    pub elapsed: Option<f64>,
    /// The app driving playback, for example "Spotify".
    pub app: Option<String>,
    /// Changes when the artwork changes. None means the app gave no artwork.
    pub art_id: Option<u32>,
}

#[cfg(target_os = "macos")]
mod platform {
    use super::Snapshot;
    use crate::art;
    use anyhow::Result;
    use image::RgbImage;
    use media_remote::{Controller, NowPlayingPerl};

    pub struct Source {
        inner: NowPlayingPerl,
    }

    impl Source {
        pub fn new() -> Result<Self> {
            Ok(Self {
                inner: NowPlayingPerl::new(),
            })
        }

        pub fn snapshot(&self) -> Option<Snapshot> {
            let guard = self.inner.get_info();
            let info = guard.as_ref()?;
            Some(Snapshot {
                title: info.title.clone().unwrap_or_default(),
                artist: info.artist.clone().unwrap_or_default(),
                album: info.album.clone().unwrap_or_default(),
                playing: info.is_playing.unwrap_or(false),
                duration: info.duration.filter(|d| d.is_finite() && *d > 0.0),
                elapsed: info.elapsed_time.filter(|e| e.is_finite() && *e >= 0.0),
                app: info.bundle_name.clone().or_else(|| info.bundle_id.clone()),
                art_id: info
                    .album_cover
                    .as_ref()
                    .map(|cover| crc32fast::hash(cover.as_bytes())),
            })
        }

        /// The current artwork, scaled and cropped for the Dial.
        pub fn artwork(&self) -> Option<RgbImage> {
            let guard = self.inner.get_info();
            let cover = guard.as_ref()?.album_cover.as_ref()?;
            Some(art::prepare(cover))
        }

        /// Width and height of the artwork as the app supplied it.
        pub fn artwork_size(&self) -> Option<(u32, u32)> {
            let guard = self.inner.get_info();
            let cover = guard.as_ref()?.album_cover.as_ref()?;
            Some((cover.width(), cover.height()))
        }

        /// Moves playback to a position in seconds. Not every app allows it.
        pub fn seek(&self, seconds: f64) {
            self.inner.set_elapsed_time(seconds.max(0.0));
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::Snapshot;
    use anyhow::{bail, Result};
    use image::RgbImage;

    pub struct Source;

    impl Source {
        pub fn new() -> Result<Self> {
            bail!("reading what is playing only works on macOS")
        }
        pub fn snapshot(&self) -> Option<Snapshot> {
            None
        }
        pub fn artwork(&self) -> Option<RgbImage> {
            None
        }
        pub fn artwork_size(&self) -> Option<(u32, u32)> {
            None
        }
        pub fn seek(&self, _seconds: f64) {}
    }
}

pub use platform::Source;

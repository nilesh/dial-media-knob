//! Keeps the Dial up to date with what is playing on the Mac. Used by both the
//! menu bar app and the `run` command.

use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};

use crate::clock::{self, ClockText};
use crate::config::Config;
use crate::dial::{self, Dial, Line};
use crate::log;
use crate::nowplaying::{Snapshot, Source};
use crate::text::{self, Renderer};
use crate::{art, protocol, volume};

pub const REPLY_TIMEOUT: Duration = Duration::from_secs(3);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(2);

/// How often the Mac's now-playing state is checked.
const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// Track details are re-sent this often even when nothing changed. It keeps
/// the Dial's progress ring in step and tells the Dial the companion is alive.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(2);
/// After a seek, the Mac's reported position can lag for a moment. A further
/// seek within this time starts from where the last one aimed.
const SEEK_CHAIN_WINDOW: Duration = Duration::from_millis(1000);
/// A new track's artwork often arrives a moment after its title. Wait this
/// long before deciding the track has none.
const ART_GRACE: Duration = Duration::from_millis(1500);
/// A jump in position larger than this, against what was expected, is a seek.
const SEEK_THRESHOLD_SECS: f64 = 1.5;
/// After the Dial reports a knob turn, the Mac's volume is read at these
/// delays: once quickly, once after the turn has settled.
const VOLUME_READ_DELAYS: [Duration; 2] = [Duration::from_millis(80), Duration::from_millis(350)];

/// The settings, shared between the menu (which changes them) and the engine
/// (which sends them to the Dial).
pub type SharedConfig = Arc<Mutex<Config>>;

/// What the app's menu shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status {
    pub connected: bool,
    pub track: Option<TrackStatus>,
}

/// Longest status text shown in the menu, in characters.
const MENU_TEXT_MAX: usize = 60;

impl Status {
    /// The menu's line about what is playing.
    pub fn menu_text(&self) -> String {
        let text = match &self.track {
            None if self.connected => "Nothing playing".to_string(),
            None => "Plug in the Dial to show what is playing".to_string(),
            Some(track) => {
                let state = if track.playing { "Playing" } else { "Paused" };
                if track.artist.is_empty() {
                    format!("{state}: {}", track.title)
                } else {
                    format!("{state}: {}, {}", track.title, track.artist)
                }
            }
        };
        if text.chars().count() <= MENU_TEXT_MAX {
            text
        } else {
            let cut: String = text.chars().take(MENU_TEXT_MAX - 3).collect();
            format!("{}...", cut.trim_end())
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackStatus {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// Sends HELLO and checks that the firmware speaks the same protocol version.
pub fn hello(dial: &mut Dial) -> Result<()> {
    dial.send(&protocol::encode(protocol::MSG_HELLO, &[]))?;
    let reply = dial.wait_reply(REPLY_TIMEOUT)?;
    log!("{reply}");
    let expected = format!("proto={}", protocol::VERSION);
    if !reply.starts_with("@HELLO") || !reply.split_whitespace().any(|field| field == expected) {
        bail!(
            "the Dial's firmware does not speak protocol version {}. Reflash the firmware or \
             rebuild this program so the two match.",
            protocol::VERSION
        );
    }
    Ok(())
}

/// Sends one frame and waits for the Dial to accept it. Returns the reply.
pub fn send_frame(dial: &mut Dial, msg_type: u8, payload: &[u8]) -> Result<String> {
    dial.send(&protocol::encode(msg_type, payload))?;
    let reply = dial.wait_reply(REPLY_TIMEOUT)?;
    if !reply.starts_with("@ACK") || !reply.split_whitespace().any(|field| field == "ok=1") {
        bail!("the Dial rejected message type {msg_type}: {reply}");
    }
    Ok(reply)
}

/// Sends the artwork, then the ring colour taken from it.
pub fn send_art(dial: &mut Dial, image: &image::RgbImage) -> Result<()> {
    let (jpeg, quality) = art::encode_jpeg(image, protocol::MAX_PAYLOAD)?;
    let started = Instant::now();
    send_frame(dial, protocol::MSG_ART, &jpeg)?;
    let accent = art::accent_colour(image);
    send_frame(dial, protocol::MSG_ACCENT, accent.as_ref().map_or(&[][..], |c| &c[..]))?;
    log!(
        "art: {} bytes at quality {quality}, ring colour {}, {} ms",
        jpeg.len(),
        accent.map_or("default".to_string(), |[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}")),
        started.elapsed().as_millis()
    );
    Ok(())
}

/// Sends the title and artist as a picture drawn with the Mac's fonts.
pub fn send_label(dial: &mut Dial, renderer: &mut Renderer, title: &str, artist: &str) -> Result<()> {
    let alpha = renderer.label(title, artist);
    let payload = protocol::label_payload(text::LABEL_WIDTH, text::LABEL_HEIGHT, &alpha);
    send_frame(dial, protocol::MSG_LABEL, &payload)?;
    Ok(())
}

/// Runs until the process ends. Survives the Dial being unplugged: it waits
/// and reconnects. `on_status` is called whenever the status changes. Changes
/// to `config` reach the Dial within a quarter of a second.
pub fn run_forever(
    port_override: Option<&str>,
    config: &SharedConfig,
    on_status: &dyn Fn(&Status),
) -> Result<()> {
    let source = Source::new()?;
    // Loading the system's fonts takes a moment, so it is done once here.
    let mut renderer = Renderer::new();
    let mut status = Status::default();
    on_status(&status);
    let mut last_error = String::new();
    loop {
        let port_name = match port_override {
            Some(name) => Ok(name.to_string()),
            None => dial::find_port(),
        };
        let result = port_name.and_then(|name| {
            let mut session = Session::open(&name)?;
            status.connected = true;
            on_status(&status);
            session.run(&source, &mut renderer, config, &mut status, on_status)
        });
        if let Err(error) = result {
            // The same failure repeats every two seconds while the Dial is
            // unplugged. Log it once.
            let text = format!("{error:#}");
            if text != last_error {
                log!("link down: {text}");
                last_error = text;
            }
        }
        if status.connected {
            status.connected = false;
            status.track = None;
            on_status(&status);
            last_error.clear();
        }
        sleep(RECONNECT_INTERVAL);
    }
}

/// One connection to the Dial, and what the Dial was last told, so only
/// changes are sent.
struct Session {
    dial: Dial,
    /// Title, artist and album of the track on the Dial. None: nothing sent.
    track: Option<(String, String, String)>,
    track_changed_at: Instant,
    playing: bool,
    /// Position last sent, and when, for spotting seeks.
    position: Option<(f64, Instant)>,
    /// None: no art sent for this track yet. Some(None): told it has no art.
    art: Option<Option<u32>>,
    idle_sent: bool,
    last_sent: Instant,
    volume: Option<volume::Volume>,
    /// Times at which to read the Mac's volume.
    volume_reads: Vec<Instant>,
    /// The settings the Dial has. None: not sent on this connection yet.
    settings: Option<Config>,
    /// The clock text the Dial is showing while idle.
    idle_clock: Option<ClockText>,
    /// Seconds to seek by, added up from the Dial's seek events.
    seek_pending: i32,
    /// Where the last seek aimed, and when.
    seek_target: Option<(f64, Instant)>,
}

impl Session {
    fn open(port_name: &str) -> Result<Self> {
        log!("Dial on {port_name}");
        let mut dial = Dial::open(port_name)?;
        hello(&mut dial)?;
        let now = Instant::now();
        Ok(Self {
            dial,
            track: None,
            track_changed_at: now,
            playing: false,
            position: None,
            art: None,
            idle_sent: false,
            last_sent: now,
            volume: None,
            volume_reads: vec![now],
            settings: None,
            idle_clock: None,
            seek_pending: 0,
            seek_target: None,
        })
    }

    /// Runs until the link fails.
    fn run(
        &mut self,
        source: &Source,
        renderer: &mut Renderer,
        config: &SharedConfig,
        status: &mut Status,
        on_status: &dyn Fn(&Status),
    ) -> Result<()> {
        let mut next_poll = Instant::now();
        loop {
            // Wait for the Dial to say something, but no longer than the next
            // thing that is due.
            let wake = self
                .volume_reads
                .iter()
                .copied()
                .fold(next_poll, Instant::min);
            match self.dial.read_line(wake)? {
                Some(Line::Event(event)) => self.handle_event(&event),
                Some(Line::Log(text)) | Some(Line::Reply(text)) => log!("dial | {text}"),
                None => {}
            }
            while let Some(event) = self.dial.take_event() {
                self.handle_event(&event);
            }

            if self.seek_pending != 0 {
                self.seek(source);
            }

            let now = Instant::now();
            if self.volume_reads.iter().any(|due| *due <= now) {
                self.volume_reads.retain(|due| *due > now);
                self.sync_volume()?;
            }
            if now >= next_poll {
                next_poll = now + POLL_INTERVAL;
                let clock_style = self.sync_settings(config)?;
                let track = self.sync_now_playing(source, renderer, clock_style)?;
                if track != status.track {
                    status.track = track;
                    on_status(status);
                }
            }
        }
    }

    fn handle_event(&mut self, event: &str) {
        if event.starts_with("@EVT vol") {
            let now = Instant::now();
            self.volume_reads = VOLUME_READ_DELAYS.iter().map(|delay| now + *delay).collect();
        } else if let Some(seconds) = event.strip_prefix("@EVT seek ") {
            if let Ok(seconds) = seconds.trim().parse::<i32>() {
                self.seek_pending += seconds;
            }
        }
    }

    /// The Dial's knob in scrub mode: move playback by the seconds asked for.
    fn seek(&mut self, source: &Source) {
        let seconds = std::mem::take(&mut self.seek_pending);
        let Some(snapshot) = source.snapshot() else {
            return;
        };
        let now = Instant::now();
        let recent = self
            .seek_target
            .filter(|(_, at)| now.duration_since(*at) < SEEK_CHAIN_WINDOW)
            .map(|(position, at)| (position, now.duration_since(at).as_secs_f64()));
        let target = seek_position(
            snapshot.elapsed.unwrap_or(0.0),
            recent,
            snapshot.playing,
            snapshot.duration,
            seconds,
        );
        log!("seek {seconds:+} s to {target:.0} s");
        source.seek(target);
        self.seek_target = Some((target, now));
    }

    /// Sends the settings if they changed. Returns the clock style, which is
    /// the one setting the companion acts on itself.
    fn sync_settings(&mut self, config: &SharedConfig) -> Result<clock::ClockStyle> {
        let wanted = config.lock().unwrap().clone();
        let clock_style = wanted.clock;
        if self.settings.as_ref() != Some(&wanted) {
            send_frame(&mut self.dial, protocol::MSG_SETTINGS, &wanted.payload())?;
            log!("settings sent: {wanted:?}");
            self.settings = Some(wanted);
        }
        Ok(clock_style)
    }

    fn sync_volume(&mut self) -> Result<()> {
        let current = volume::read();
        if current != self.volume {
            let (percent, muted) = current.map_or((None, false), |v| (v.percent, v.muted));
            send_frame(
                &mut self.dial,
                protocol::MSG_VOLUME,
                &protocol::volume_payload(percent, muted),
            )?;
            self.volume = current;
        }
        Ok(())
    }

    /// Sends whatever changed since the last call. Returns what is playing.
    fn sync_now_playing(
        &mut self,
        source: &Source,
        renderer: &mut Renderer,
        clock_style: clock::ClockStyle,
    ) -> Result<Option<TrackStatus>> {
        let now = Instant::now();
        let keepalive_due = now.duration_since(self.last_sent) >= KEEPALIVE_INTERVAL;

        let snapshot = source.snapshot().filter(|s| !is_empty(s));
        let Some(snapshot) = snapshot else {
            let clock = clock::now(clock_style);
            if !self.idle_sent || keepalive_due || clock != self.idle_clock {
                if !self.idle_sent {
                    log!("nothing playing");
                }
                let payload = clock.as_ref().map_or(Vec::new(), |text| {
                    protocol::idle_payload(&text.time, &text.suffix, &text.date)
                });
                send_frame(&mut self.dial, protocol::MSG_IDLE, &payload)?;
                self.idle_clock = clock;
                self.idle_sent = true;
                self.track = None;
                self.art = None;
                self.position = None;
                self.last_sent = now;
            }
            return Ok(None);
        };
        self.idle_sent = false;

        let key = (
            snapshot.title.clone(),
            snapshot.artist.clone(),
            snapshot.album.clone(),
        );
        let track_changed = self.track.as_ref() != Some(&key);
        if track_changed {
            log!(
                "now playing: {} / {} ({})",
                snapshot.title,
                snapshot.artist,
                snapshot.app.as_deref().unwrap_or("unknown app")
            );
            self.track = Some(key);
            self.track_changed_at = now;
            self.art = None;
        }

        let elapsed = snapshot.elapsed.unwrap_or(0.0);
        let seeked = match self.position {
            Some((sent, at)) => {
                let expected = sent
                    + if self.playing {
                        now.duration_since(at).as_secs_f64()
                    } else {
                        0.0
                    };
                (elapsed - expected).abs() > SEEK_THRESHOLD_SECS
            }
            None => true,
        };
        if track_changed || seeked || snapshot.playing != self.playing || keepalive_due {
            let payload = protocol::track_payload(
                &snapshot.title,
                &snapshot.artist,
                snapshot.playing,
                snapshot.duration.map(to_millis),
                to_millis(elapsed),
                true,
            );
            send_frame(&mut self.dial, protocol::MSG_TRACK, &payload)?;
            if track_changed {
                send_label(&mut self.dial, renderer, &snapshot.title, &snapshot.artist)?;
            }
            self.playing = snapshot.playing;
            self.position = Some((elapsed, now));
            self.last_sent = now;
        }

        match snapshot.art_id {
            Some(id) if self.art != Some(Some(id)) => {
                if let Some(image) = source.artwork() {
                    send_art(&mut self.dial, &image)?;
                    self.art = Some(Some(id));
                }
            }
            None if self.art.is_none()
                && now.duration_since(self.track_changed_at) >= ART_GRACE =>
            {
                log!("art: this track has none");
                send_frame(&mut self.dial, protocol::MSG_ART, &[])?;
                send_frame(&mut self.dial, protocol::MSG_ACCENT, &[])?;
                self.art = Some(None);
            }
            _ => {}
        }
        Ok(Some(TrackStatus {
            title: snapshot.title,
            artist: snapshot.artist,
            playing: snapshot.playing,
        }))
    }
}

/// True when the Mac reports a player but nothing worth showing.
/// Where to move playback to. `reported` is the position the Mac gives now.
/// `recent` is the target of a seek made a moment ago and how long ago that
/// was: the Mac may not have caught up with it, so it is the better start.
fn seek_position(
    reported: f64,
    recent: Option<(f64, f64)>,
    playing: bool,
    duration: Option<f64>,
    seconds: i32,
) -> f64 {
    let start = match recent {
        Some((target, age)) => target + if playing { age } else { 0.0 },
        None => reported,
    };
    let mut target = start + seconds as f64;
    if let Some(duration) = duration {
        // Stop a second short of the end, so a long spin does not skip the track.
        target = target.min(duration - 1.0);
    }
    target.max(0.0)
}

fn is_empty(snapshot: &Snapshot) -> bool {
    snapshot.title.is_empty() && snapshot.artist.is_empty() && snapshot.art_id.is_none()
}

fn to_millis(seconds: f64) -> u32 {
    (seconds.max(0.0) * 1000.0).min(u32::MAX as f64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(title: &str, artist: &str, playing: bool) -> Status {
        Status {
            connected: true,
            track: Some(TrackStatus {
                title: title.to_string(),
                artist: artist.to_string(),
                playing,
            }),
        }
    }

    #[test]
    fn menu_text_describes_the_track() {
        assert_eq!(status("Passage", "mell-\u{f8}", true).menu_text(), "Playing: Passage, mell-\u{f8}");
        assert_eq!(status("Passage", "", false).menu_text(), "Paused: Passage");
    }

    #[test]
    fn seek_starts_from_the_reported_position() {
        assert_eq!(seek_position(60.0, None, true, Some(240.0), 5), 65.0);
        assert_eq!(seek_position(60.0, None, true, Some(240.0), -15), 45.0);
    }

    #[test]
    fn quick_seeks_build_on_each_other() {
        // The Mac still reports 60 s, but a seek to 65 s went out 0.2 s ago.
        let target = seek_position(60.2, Some((65.0, 0.2)), true, Some(240.0), 5);
        assert!((target - 70.2).abs() < 1e-9);
        // Paused: the position does not move on between seeks.
        assert_eq!(seek_position(60.0, Some((65.0, 0.2)), false, Some(240.0), 5), 70.0);
    }

    #[test]
    fn seek_stays_inside_the_track() {
        assert_eq!(seek_position(3.0, None, true, Some(240.0), -10), 0.0);
        assert_eq!(seek_position(236.0, None, true, Some(240.0), 10), 239.0);
        assert_eq!(seek_position(236.0, None, true, None, 10), 246.0);
    }

    #[test]
    fn menu_text_without_a_track() {
        let connected = Status { connected: true, track: None };
        assert_eq!(connected.menu_text(), "Nothing playing");
        assert_eq!(Status::default().menu_text(), "Plug in the Dial to show what is playing");
    }

    #[test]
    fn long_menu_text_is_cut_by_characters() {
        let text = status(&"\u{0905}".repeat(100), "x", true).menu_text();
        assert_eq!(text.chars().count(), 60);
        assert!(text.ends_with("..."));
    }
}

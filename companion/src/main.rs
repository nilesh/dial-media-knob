//! dial-companion: the Mac side of the Dial Media Knob.
//!
//! Started with no arguments (as the app is), it lives in the menu bar and
//! keeps the Dial's screen up to date: album art, title, artist, progress and
//! volume. The commands are for testing from a terminal.

// The menu bar parts only exist on macOS. On other systems, where this is
// built just to run the tests, the code they use would be reported as unused.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

#[cfg(target_os = "macos")]
mod app;
mod art;
mod clock;
mod config;
mod dial;
mod engine;
mod logger;
mod login;
mod nowplaying;
mod paths;
mod protocol;
mod shots;
mod text;
mod volume;

use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

use dial::{Dial, Line};
use nowplaying::Source;

const USAGE: &str = "\
Usage: dial-companion [--port PATH] [command]

With no command it runs as the menu bar app.

Commands:
  run            Keep the Dial showing what is playing, logging to the terminal
  now            Print what the Mac reports as playing. Does not need the Dial
  hello          Check the link to the Dial
  test           Show the built-in test image
  send <image>   Show an image file (JPEG or PNG, any size)
  monitor        Print the Dial's log until Ctrl-C
  screenshot <file.png>     Save a picture of what the Dial is showing
  screenshots <folder>      Save pictures of every screen, using a made-up track
  label <title> <artist> <file.png>
                 Save the title picture as the Mac draws it. Does not need the Dial

Only one program can use the Dial's serial port. Quit the menu bar app before
using these commands or flashing firmware.";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut port_name = None;
    if args.first().map(String::as_str) == Some("--port") {
        if args.len() < 2 {
            bail!("--port needs a path\n\n{USAGE}");
        }
        port_name = Some(args.remove(1));
        args.remove(0);
    }
    let Some(command) = args.first().cloned() else {
        return run_app();
    };
    match command.as_str() {
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            return Ok(());
        }
        "now" => return now(),
        "label" => {
            let [_, title, artist, path] = args.as_slice() else {
                bail!("label needs a title, an artist and a file\n\n{USAGE}");
            };
            let alpha = text::Renderer::new().label(title, artist);
            text::preview(&alpha).save(path).with_context(|| format!("could not write {path}"))?;
            println!("Saved {path}");
            return Ok(());
        }
        "run" => {
            let config = Arc::new(Mutex::new(config::Config::load()));
            return engine::run_forever(port_name.as_deref(), &config, &|_| {});
        }
        _ => {}
    }

    let port_name = match port_name {
        Some(name) => name,
        None => dial::find_port()?,
    };
    println!("Dial on {port_name}");
    let mut dial = Dial::open(&port_name)?;

    match command.as_str() {
        "hello" => engine::hello(&mut dial),
        "test" => {
            engine::hello(&mut dial)?;
            show_still(&mut dial, &art::test_image())
        }
        "send" => {
            let Some(path) = args.get(1) else {
                bail!("send needs an image path\n\n{USAGE}");
            };
            let image = image::open(path).with_context(|| format!("could not read {path}"))?;
            engine::hello(&mut dial)?;
            show_still(&mut dial, &art::prepare(&image))
        }
        "monitor" => monitor(&mut dial),
        "screenshot" => {
            let Some(path) = args.get(1) else {
                bail!("screenshot needs a file name\n\n{USAGE}");
            };
            engine::hello(&mut dial)?;
            shots::framed(&shots::capture(&mut dial, protocol::SCENE_CURRENT)?)
                .save(path)
                .with_context(|| format!("could not write {path}"))?;
            println!("Saved {path}");
            Ok(())
        }
        "screenshots" => {
            let Some(folder) = args.get(1) else {
                bail!("screenshots needs a folder\n\n{USAGE}");
            };
            engine::hello(&mut dial)?;
            shots::save_demo_set(&mut dial, std::path::Path::new(folder))
        }
        other => bail!("unknown command \"{other}\"\n\n{USAGE}"),
    }
}

#[cfg(target_os = "macos")]
fn run_app() -> Result<()> {
    app::run()
}

#[cfg(not(target_os = "macos"))]
fn run_app() -> Result<()> {
    bail!("the menu bar app only runs on macOS\n\n{USAGE}")
}

/// Shows a still image with a made-up track, so the now-playing screen can be
/// checked without any music.
fn show_still(dial: &mut Dial, image: &image::RgbImage) -> Result<()> {
    engine::send_art(dial, image)?;
    let (title, artist) = ("Monsoon Static", "The Paper Lanterns");
    let track = protocol::track_payload(title, artist, true, Some(240_000), 91_000, true);
    engine::send_frame(dial, protocol::MSG_TRACK, &track)?;
    engine::send_label(dial, &mut text::Renderer::new(), title, artist)?;
    println!("The Dial shows it for a few seconds, then falls back to \"Controls only\".");
    Ok(())
}

/// Prints what the Mac reports as playing.
fn now() -> Result<()> {
    let source = Source::new()?;
    println!("Waiting for the Mac's now-playing data...");
    for _ in 0..5 {
        sleep(Duration::from_secs(1));
        match source.snapshot() {
            Some(snapshot) => {
                println!("{snapshot:#?}");
                match source.artwork_size() {
                    Some((width, height)) => println!("artwork: {width} x {height}"),
                    None => println!("artwork: none"),
                }
                println!("volume: {:?}", volume::read());
                return Ok(());
            }
            None => println!("nothing yet"),
        }
    }
    bail!("the Mac reported nothing. Start some music and try again.")
}

fn monitor(dial: &mut Dial) -> Result<()> {
    loop {
        match dial.read_line(Instant::now() + Duration::from_secs(1))? {
            Some(Line::Reply(text)) | Some(Line::Event(text)) | Some(Line::Log(text)) => {
                println!("dial | {text}")
            }
            None => {}
        }
    }
}

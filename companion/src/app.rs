//! The menu bar app: an icon in the macOS menu bar, with no Dock icon, that
//! runs the engine in the background.

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::clock::ClockStyle;
use crate::config::{self, Beeps, Brightness, Config};
use crate::engine::{self, SharedConfig, Status};
use crate::{art, log, logger, login, paths};

enum UserEvent {
    Menu(MenuEvent),
    Status(Status),
}

/// Everything in the menu that changes or is clicked.
struct MenuParts {
    _tray: TrayIcon,
    dial_line: MenuItem,
    track_line: MenuItem,
    brightness: Vec<(CheckMenuItem, Brightness)>,
    beeps: Vec<(CheckMenuItem, Beeps)>,
    screen_off: Vec<(CheckMenuItem, u16)>,
    clock: Vec<(CheckMenuItem, ClockStyle)>,
    show_title: CheckMenuItem,
    art_motion: CheckMenuItem,
    login_item: CheckMenuItem,
    log_item: MenuItem,
    quit_item: MenuItem,
}

pub fn run() -> Result<()> {
    std::fs::create_dir_all(paths::support_dir())?;
    let Some(_lock) = single_instance_lock()? else {
        // Another copy is already in the menu bar.
        return Ok(());
    };
    logger::use_file(&paths::log_file())?;
    log!("started, version {}", env!("CARGO_PKG_VERSION"));

    let shared_config: SharedConfig = Arc::new(Mutex::new(Config::load()));

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);

    let menu_proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let _ = menu_proxy.send_event(UserEvent::Menu(event));
    })));

    let status_proxy = event_loop.create_proxy();
    let engine_config = shared_config.clone();
    std::thread::Builder::new()
        .name("engine".into())
        .spawn(move || {
            let result = engine::run_forever(None, &engine_config, &|status: &Status| {
                let _ = status_proxy.send_event(UserEvent::Status(status.clone()));
            });
            if let Err(error) = result {
                log!("engine stopped: {error:#}");
            }
        })?;

    let executable = std::env::current_exe().context("could not find the app's own path")?;
    let mut parts: Option<MenuParts> = None;
    let mut status = Status::default();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            // The menu bar icon has to be created once the event loop is running.
            Event::NewEvents(StartCause::Init) => {
                let config = shared_config.lock().unwrap().clone();
                match build_menu(&config, login::is_enabled(&executable)) {
                    Ok(built) => {
                        show_status(&built, &status);
                        parts = Some(built);
                    }
                    Err(error) => {
                        log!("could not create the menu bar icon: {error:#}");
                        std::process::exit(1);
                    }
                }
            }
            Event::UserEvent(UserEvent::Status(new_status)) => {
                status = new_status;
                if let Some(parts) = &parts {
                    show_status(parts, &status);
                }
            }
            Event::UserEvent(UserEvent::Menu(event)) => {
                if let Some(parts) = &parts {
                    handle_click(parts, &event.id, &shared_config, &executable);
                }
            }
            _ => {}
        }
    });
}

fn build_menu(config: &Config, launch_at_login: bool) -> Result<MenuParts> {
    let dial_line = MenuItem::new("Dial: looking for it", false, None);
    let track_line = MenuItem::new("Nothing playing", false, None);

    let brightness_menu = Submenu::new("Brightness", true);
    let mut brightness = Vec::new();
    for level in Brightness::ALL {
        let item = CheckMenuItem::new(level.label(), true, config.brightness == level, None);
        brightness_menu.append(&item)?;
        brightness.push((item, level));
    }

    let beeps_menu = Submenu::new("Beeps", true);
    let mut beeps = Vec::new();
    for level in Beeps::ALL {
        let item = CheckMenuItem::new(level.label(), true, config.beeps == level, None);
        beeps_menu.append(&item)?;
        beeps.push((item, level));
    }

    let screen_off_menu = Submenu::new("Screen Off When Idle", true);
    let mut screen_off = Vec::new();
    for minutes in config::SCREEN_OFF_CHOICES {
        let item = CheckMenuItem::new(
            config::screen_off_label(minutes),
            true,
            config.screen_off_minutes == minutes,
            None,
        );
        screen_off_menu.append(&item)?;
        screen_off.push((item, minutes));
    }

    let clock_menu = Submenu::new("Clock When Idle", true);
    let mut clock = Vec::new();
    for style in ClockStyle::ALL {
        let item = CheckMenuItem::new(style.label(), true, config.clock == style, None);
        clock_menu.append(&item)?;
        clock.push((item, style));
    }

    let show_title = CheckMenuItem::new("Show Title and Artist", true, config.show_title, None);
    let art_motion = CheckMenuItem::new("Art Motion", true, config.art_motion, None);
    let login_item = CheckMenuItem::new("Launch at Login", true, launch_at_login, None);
    let log_item = MenuItem::new("Open Log", true, None);
    let quit_item = MenuItem::new(format!("Quit {}", paths::APP_NAME), true, None);

    let menu = Menu::new();
    menu.append(&dial_line)?;
    menu.append(&track_line)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&brightness_menu)?;
    menu.append(&beeps_menu)?;
    menu.append(&screen_off_menu)?;
    menu.append(&clock_menu)?;
    menu.append(&show_title)?;
    menu.append(&art_motion)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&login_item)?;
    menu.append(&log_item)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&quit_item)?;

    let (pixels, size) = art::menu_bar_icon();
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        // A template icon is tinted by macOS to suit a light or dark menu bar.
        .with_icon_templated(Icon::from_rgba(pixels, size, size)?)
        .with_tooltip(paths::APP_NAME)
        .build()?;

    Ok(MenuParts {
        _tray: tray,
        dial_line,
        track_line,
        brightness,
        beeps,
        screen_off,
        clock,
        show_title,
        art_motion,
        login_item,
        log_item,
        quit_item,
    })
}

fn show_status(parts: &MenuParts, status: &Status) {
    parts.dial_line.set_text(if status.connected {
        "Dial: connected"
    } else {
        "Dial: not connected"
    });
    parts.track_line.set_text(status.menu_text());
}

fn handle_click(parts: &MenuParts, id: &MenuId, shared_config: &SharedConfig, executable: &Path) {
    if id == parts.quit_item.id() {
        log!("quit from the menu");
        std::process::exit(0);
    }
    if id == parts.log_item.id() {
        let _ = Command::new("/usr/bin/open").arg(paths::log_file()).spawn();
        return;
    }
    if id == parts.login_item.id() {
        // The click has already flipped the tick.
        let wanted = parts.login_item.is_checked();
        match login::set_enabled(wanted, executable) {
            Ok(()) => log!("launch at login: {}", if wanted { "on" } else { "off" }),
            Err(error) => {
                log!("could not change launch at login: {error}");
                parts.login_item.set_checked(!wanted);
            }
        }
        return;
    }

    // Everything else is a setting. Work out the new settings, then make the
    // ticks match them: the items in each group behave like radio buttons, and
    // a click on the ticked one must leave it ticked.
    let mut config = shared_config.lock().unwrap().clone();
    if let Some((_, level)) = parts.brightness.iter().find(|(item, _)| item.id() == id) {
        config.brightness = *level;
    } else if let Some((_, level)) = parts.beeps.iter().find(|(item, _)| item.id() == id) {
        config.beeps = *level;
    } else if let Some((_, minutes)) = parts.screen_off.iter().find(|(item, _)| item.id() == id) {
        config.screen_off_minutes = *minutes;
    } else if let Some((_, style)) = parts.clock.iter().find(|(item, _)| item.id() == id) {
        config.clock = *style;
    } else if id == parts.show_title.id() {
        config.show_title = parts.show_title.is_checked();
    } else if id == parts.art_motion.id() {
        config.art_motion = parts.art_motion.is_checked();
    } else {
        return;
    }
    for (item, level) in &parts.brightness {
        item.set_checked(*level == config.brightness);
    }
    for (item, level) in &parts.beeps {
        item.set_checked(*level == config.beeps);
    }
    for (item, minutes) in &parts.screen_off {
        item.set_checked(*minutes == config.screen_off_minutes);
    }
    for (item, style) in &parts.clock {
        item.set_checked(*style == config.clock);
    }

    if let Err(error) = config.save() {
        log!("could not save the settings: {error}");
    }
    // The engine notices the change and sends it to the Dial.
    *shared_config.lock().unwrap() = config;
}

/// Holds an exclusive lock for as long as the app runs. Returns None if
/// another copy already holds it.
fn single_instance_lock() -> Result<Option<File>> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(paths::lock_file())
        .context("could not open the lock file")?;
    // SAFETY: flock is given a file descriptor that stays open for the call.
    let locked = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    Ok(locked.then_some(file))
}

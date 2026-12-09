//! Owns libmpv on a dedicated thread and exposes a command/status pair to egui.
//!
//! libmpv creates its own video window (Kurose draws the HUD and controls), so the UI
//! never blocks on decoding and no GPU interop is required. If `mpv-2.dll` is absent
//! the status reports that clearly and the rest of the app keeps running.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kurose_media::mpv::{self, Mpv};

#[derive(Debug, Clone, Default)]
pub struct PlayerStatus {
    pub available: bool,
    pub active: bool,
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub speed: f32,
    pub volume: f32,
    pub error: Option<String>,
    pub ended: bool,
}

#[derive(Debug, Clone)]
pub enum PlayerCommand {
    Load {
        url: String,
        referer: Option<String>,
        title: String,
        start: f64,
    },
    Toggle,
    Play,
    Pause,
    Seek(f64),
    SeekRelative(f64),
    Speed(f32),
    Volume(f32),
    Subtitle(String),
    Audio(String),
    Stop,
    Shutdown,
}

pub struct PlayerHandle {
    pub commands: Sender<PlayerCommand>,
    pub status: Arc<Mutex<PlayerStatus>>,
}

impl PlayerHandle {
    pub fn send(&self, command: PlayerCommand) {
        let _ = self.commands.send(command);
    }

    pub fn snapshot(&self) -> PlayerStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

pub fn spawn() -> PlayerHandle {
    let (tx, rx) = mpsc::channel();
    let status = Arc::new(Mutex::new(PlayerStatus {
        speed: 1.0,
        volume: 1.0,
        ..Default::default()
    }));
    let thread_status = status.clone();
    std::thread::Builder::new()
        .name("kurose-mpv".into())
        .spawn(move || {
            let player = match Mpv::load_default() {
                Ok(player) => {
                    configure(&player);
                    let mut guard = thread_status.lock().unwrap();
                    guard.available = true;
                    guard.error = None;
                    Some(player)
                }
                Err(error) => {
                    let mut guard = thread_status.lock().unwrap();
                    guard.available = false;
                    guard.error = Some(error.to_string());
                    None
                }
            };

            loop {
                match rx.recv_timeout(Duration::from_millis(120)) {
                    Ok(PlayerCommand::Shutdown) => break,
                    Ok(command) => {
                        if let Some(player) = &player {
                            apply(player, command, &thread_status);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                if let Some(player) = &player {
                    refresh(player, &thread_status);
                }
            }
        })
        .expect("spawn mpv thread");
    PlayerHandle {
        commands: tx,
        status,
    }
}

fn configure(player: &Mpv) {
    for (option, value) in [
        ("force-window", "yes"),
        ("keep-open", "yes"),
        ("osc", "no"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("config", "no"),
        ("hwdec", "auto-safe"),
        ("vo", "gpu-next"),
        ("profile", "fast"),
        ("cache", "yes"),
        ("demuxer-max-bytes", "512MiB"),
    ] {
        let _ = player.set_option(option, value);
    }
    let _ = player.set_volume(1.0);
    let _ = player.observe_properties();
}

fn apply(player: &Mpv, command: PlayerCommand, status: &Arc<Mutex<PlayerStatus>>) {
    let result = match command {
        PlayerCommand::Load {
            url,
            referer,
            title,
            start,
        } => {
            {
                let mut guard = status.lock().unwrap();
                guard.active = true;
                guard.title = title;
                guard.ended = false;
                guard.position = start;
                guard.duration = 0.0;
            }
            player
                .load_file(&url, referer.as_deref())
                .and_then(|_| {
                    if start > 1.0 {
                        player.seek_absolute(start)
                    } else {
                        Ok(())
                    }
                })
                .and_then(|_| player.play())
        }
        PlayerCommand::Toggle => player.toggle_pause(),
        PlayerCommand::Play => player.play(),
        PlayerCommand::Pause => player.pause(),
        PlayerCommand::Seek(position) => player.seek_absolute(position.max(0.0)),
        PlayerCommand::SeekRelative(delta) => {
            player.command(&["seek", &format!("{delta:.3}"), "relative"])
        }
        PlayerCommand::Speed(speed) => player.set_speed(speed),
        PlayerCommand::Volume(volume) => player.set_volume(volume),
        PlayerCommand::Subtitle(language) => player.select_subtitles("auto", Some(&language)),
        PlayerCommand::Audio(language) => player.select_audio("auto", Some(&language)),
        PlayerCommand::Stop => {
            let _ = player.command(&["stop"]);
            let mut guard = status.lock().unwrap();
            guard.active = false;
            guard.ended = false;
            Ok(())
        }
        PlayerCommand::Shutdown => Ok(()),
    };
    if let Err(error) = result {
        if let Ok(mut guard) = status.lock() {
            guard.error = Some(error.to_string());
        }
    }
}

fn refresh(player: &Mpv, status: &Arc<Mutex<PlayerStatus>>) {
    while let Some(event) = player.poll_event() {
        if event.id == mpv::event::END_FILE {
            if let Ok(mut guard) = status.lock() {
                guard.ended = true;
                guard.active = false;
            }
        }
    }
    let position = player.get_f64("time-pos").unwrap_or(0.0);
    let duration = player.get_f64("duration").unwrap_or(0.0);
    let paused = player.get_bool("pause").unwrap_or(false);
    let speed = player.get_f64("speed").unwrap_or(1.0) as f32;
    let volume = player.get_f64("volume").unwrap_or(100.0) as f32 / 100.0;
    let active = player
        .get_property("path")
        .map(|path| !path.is_empty())
        .unwrap_or(false);
    if let Ok(mut guard) = status.lock() {
        guard.position = position;
        guard.duration = duration;
        guard.paused = paused;
        guard.speed = speed;
        guard.volume = volume;
        guard.active = guard.active && active;
    }
}

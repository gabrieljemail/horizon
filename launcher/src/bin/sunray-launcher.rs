//! Sunray's launcher front-end: the main layout in Pincel, over the launcher's
//! backend. The GPUI front-end (`main.rs`) is still built beside it.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use horizon_launcher::backend::{self, Job, Msg, Release, Running};
use horizon_launcher::instances;
use pincel_window::{App, Canvas, Options};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

const LAYOUT: &str = include_str!("../../ui/sunray.xml");
const VERSION_ROWS: usize = 5;
const LOG_ROWS: usize = 4;
/// The row for the game built beside this launcher.
const LOCAL: &str = "Sunray (this build)";

struct Launcher {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// `Sunray.exe` next to the launcher, if there is one.
    local: Option<PathBuf>,
    versions: Vec<String>,
    selected: usize,
    releases: Vec<Release>,
    fetching: bool,
    installing: bool,
    game: Option<Running>,
    status: String,
    log: VecDeque<String>,
}

impl Launcher {
    fn new() -> Launcher {
        let (tx, rx) = channel();
        let local = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("Sunray.exe")))
            .filter(|game| game.is_file());
        let mut launcher = Launcher {
            tx,
            rx,
            local,
            versions: Vec::new(),
            selected: 0,
            releases: Vec::new(),
            fetching: false,
            installing: false,
            game: None,
            status: String::new(),
            log: VecDeque::new(),
        };
        launcher.read_versions();
        launcher.fetch_releases();
        launcher
    }

    fn read_versions(&mut self) {
        self.versions = self.local.iter().map(|_| LOCAL.to_owned()).collect();
        self.versions.extend(backend::installed());
        self.selected = self.selected.min(self.versions.len().saturating_sub(1));
    }

    fn fetch_releases(&mut self) {
        if self.fetching {
            return;
        }
        self.fetching = true;
        self.status = "Loading releases...".into();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Releases(backend::releases()));
        });
    }

    fn install_latest(&mut self) {
        if self.installing {
            return;
        }
        let Some(release) = backend::latest(&self.releases).cloned() else {
            self.status = "No release list yet: press Refresh".into();
            return;
        };
        if backend::is_installed(&release.tag) {
            self.status = format!("{} is already installed", release.tag);
            return;
        }
        self.installing = true;
        self.status = format!("Installing {}...", release.tag);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let tag = release.tag.clone();
            let result = backend::install(&release, |done| {
                let _ = tx.send(Msg::Progress(tag.clone(), done));
            });
            let _ = tx.send(Msg::Installed(tag, result));
        });
    }

    fn play(&mut self) {
        if let Some(game) = &self.game {
            if let Ok(mut child) = game.child.lock() {
                let _ = child.kill();
            }
            return;
        }
        let Some(version) = self.versions.get(self.selected).cloned() else {
            self.status = "Install a version first".into();
            return;
        };
        let command = match &self.local {
            Some(game) if version == LOCAL => local_command(game, &self.versions),
            _ if !backend::is_prepared(&version) => Err(format!(
                "{version} is not prepared yet: prepare it in the Horizon launcher"
            )),
            _ => Ok(backend::client_command(&version)),
        };
        match command.and_then(|c| backend::spawn(Job::Client, c, self.tx.clone())) {
            Ok(running) => {
                self.game = Some(running);
                self.log.clear();
                self.status = format!("Playing {version}");
            }
            Err(error) => self.status = error,
        }
    }

    fn read_messages(&mut self) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Msg::Releases(result) => {
                    self.fetching = false;
                    match result {
                        Ok(releases) => {
                            self.status = match backend::latest(&releases) {
                                Some(latest) => format!("Latest release: {}", latest.tag),
                                None => "No releases found".into(),
                            };
                            self.releases = releases;
                        }
                        Err(error) => self.status = error,
                    }
                }
                Msg::Progress(tag, done) => {
                    self.status = format!("Installing {tag}: {:.0}%", done * 100.0);
                }
                Msg::Installed(tag, result) => {
                    self.installing = false;
                    self.status = match result {
                        Ok(()) => format!("Installed {tag}"),
                        Err(error) => error,
                    };
                    self.read_versions();
                }
                Msg::Line(_, line) => {
                    if self.log.len() == LOG_ROWS {
                        self.log.pop_front();
                    }
                    self.log.push_back(line.chars().take(110).collect());
                }
                Msg::Exit(Job::Client, result) => {
                    self.game = None;
                    self.status = match result {
                        Ok(()) => "The game closed".into(),
                        Err(error) => error,
                    };
                }
                _ => {}
            }
        }
    }

    fn show(&self, canvas: &mut Canvas) {
        let mut set = |id: &str, text: &str| {
            if let Some(element) = canvas.root.find_mut(id) {
                element.set_text(text);
            }
        };
        set("instance", &instances::selected().name);
        set(
            "selected",
            self.versions
                .get(self.selected)
                .map_or("No version installed", String::as_str),
        );
        set("playLabel", if self.game.is_some() { "Stop" } else { "Play" });
        set("status", &self.status);
        for row in 0..VERSION_ROWS {
            let label = match self.versions.get(row) {
                Some(v) if row == self.selected => format!("> {v}"),
                Some(v) => v.clone(),
                None => "-".into(),
            };
            set(&format!("version{row}"), &label);
        }
        for row in 0..LOG_ROWS {
            set(&format!("log{row}"), self.log.get(row).map_or(" ", String::as_str));
        }
    }
}

/// The game beside the launcher, on the resources of a prepared install.
fn local_command(game: &Path, versions: &[String]) -> Result<Command, String> {
    let resources = versions
        .iter()
        .filter(|v| *v != LOCAL)
        .find(|v| backend::is_prepared(v))
        .map(|v| backend::resources(v))
        .ok_or("Sunray needs game files: install and prepare a version first")?;
    let home = backend::game_home();
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let mut command = Command::new(game);
    command
        .current_dir(&home)
        .env("HORIZON_HOME", &home)
        .arg("--resources")
        .arg(resources);
    Ok(command)
}

impl App for Launcher {
    fn frame(&mut self, canvas: &mut Canvas) -> bool {
        for event in canvas.take_events() {
            match event.name.as_str() {
                "play" => self.play(),
                "install" => self.install_latest(),
                "refresh" => {
                    self.read_versions();
                    self.fetch_releases();
                }
                "home" => {}
                "versions" | "instances" | "mods" | "servers" | "settings" => {
                    self.status = "Not ported to Pincel yet".into();
                }
                pick => {
                    if let Some(row) = pick.strip_prefix("pick").and_then(|n| n.parse().ok()) {
                        if row < self.versions.len() {
                            self.selected = row;
                        }
                    }
                }
            }
        }
        self.read_messages();
        self.show(canvas);
        true
    }

    fn poll(&self) -> Option<Duration> {
        (self.fetching || self.installing || self.game.is_some())
            .then_some(Duration::from_millis(100))
    }
}

/// Loads the layout on the first frame.
struct Main {
    launcher: Launcher,
    loaded: bool,
}

impl App for Main {
    fn frame(&mut self, canvas: &mut Canvas) -> bool {
        if !self.loaded {
            if let Err(error) = canvas.load_xml(LAYOUT, Path::new(".")) {
                eprintln!("Sunray: the layout is wrong: {error}");
                return false;
            }
            self.loaded = true;
        }
        self.launcher.frame(canvas)
    }

    fn poll(&self) -> Option<Duration> {
        self.launcher.poll()
    }
}

fn main() {
    let options = Options {
        title: "Sunray Launcher".into(),
        width: 960.0,
        height: 640.0,
        background: pincel_core::style::Color {
            r: 16,
            g: 16,
            b: 16,
            a: 1.0,
        },
    };
    let app = Main {
        launcher: Launcher::new(),
        loaded: false,
    };
    if let Err(error) = pincel_window::run(options, app) {
        eprintln!("Sunray: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_loads_and_has_what_the_launcher_writes_to() {
        let mut canvas = Canvas::new();
        canvas.load_xml(LAYOUT, Path::new(".")).unwrap();
        let ids = ["instance", "selected", "playLabel", "status"];
        let rows = (0..VERSION_ROWS).map(|i| format!("version{i}"));
        let lines = (0..LOG_ROWS).map(|i| format!("log{i}"));
        for id in ids.map(String::from).into_iter().chain(rows).chain(lines) {
            assert!(canvas.root.find(&id).is_some(), "{id}");
        }
    }
}

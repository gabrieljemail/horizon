//! Pincel-Horizon's launcher front-end: the main layout in Pincel, over the launcher's
//! backend. The GPUI front-end (`main.rs`) is still built beside it.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use horizon_launcher::backend::{self, Job, Msg, Release, Running};
use horizon_launcher::account::Accounts;
use horizon_launcher::instances::{self, Instance};
use pincel_core::font::register_family_collection;
use pincel_core::markup::set_attribute;
use pincel_window::{App, Canvas, Options};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

const LAYOUT: &str = include_str!("../../../pincel-ui/launcher/main.xml");

/// The folder holding `main.xml`: `pincel-ui/launcher` beside the executable,
/// else the source one, so it can be restyled without a rebuild.
fn layout_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("pincel-ui").join("launcher")))
        .filter(|dir| dir.join("main.xml").is_file())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../pincel-ui/launcher"))
}

/// Registers the design's font, then loads the layout with its icons.
fn load(canvas: &mut Canvas) -> Result<(), String> {
    let dir = layout_dir();
    if let Ok(inter) = std::fs::read(dir.join("../Inter.ttc")) {
        static INTER: std::sync::Once = std::sync::Once::new();
        INTER.call_once(|| {
            if let Err(error) = register_family_collection("Inter", inter, None) {
                eprintln!("Pincel-Horizon: Inter: {error}");
            }
        });
    }
    let xml = std::fs::read_to_string(dir.join("main.xml")).unwrap_or_else(|_| LAYOUT.to_owned());
    canvas.load_xml(&xml, &dir).map_err(|error| error.to_string())
}

fn attribute(canvas: &mut Canvas, id: &str, name: &str, value: &str) {
    if let Some(element) = canvas.root.find_mut(id) {
        let _ = set_attribute(element, name, value, Path::new("."));
    }
}

const VERSION_ROWS: usize = 5;
const INSTANCE_ROWS: usize = 6;
const LOG_ROWS: usize = 40;
const PAGES: [&str; 5] = ["home", "mods", "servers", "versions", "settings"];
/// The row for the game built beside this launcher.
const LOCAL: &str = "Pincel-Horizon (this build)";

struct Launcher {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// `Pincel-Horizon.exe` next to the launcher, if there is one.
    local: Option<PathBuf>,
    versions: Vec<String>,
    selected: usize,
    releases: Vec<Release>,
    fetching: bool,
    installing: bool,
    game: Option<Running>,
    status: String,
    log: VecDeque<String>,
    page: &'static str,
    instances: Vec<Instance>,
    instance: Instance,
    account: Option<String>,
}

impl Launcher {
    fn new() -> Launcher {
        let (tx, rx) = channel();
        let local = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("Pincel-Horizon.exe")))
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
            page: PAGES[0],
            instances: instances::list(),
            instance: instances::selected(),
            account: Accounts::load().selected().map(|a| a.name.clone()),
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

    fn select_instance(&mut self, row: usize) {
        let Some(id) = self.instances.get(row).map(|i| i.id.clone()) else {
            return;
        };
        match instances::select(&id) {
            Ok(instance) => {
                if let Some(at) = self.versions.iter().position(|v| Some(v) == instance.version.as_ref()) {
                    self.selected = at;
                }
                self.instance = instance;
            }
            Err(error) => self.status = error,
        }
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
                    self.log.push_back(line.chars().take(400).collect());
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
        let version = self.versions.get(self.selected).map(String::as_str);
        set("instance", &self.instance.name);
        set("selected", version.unwrap_or("No version installed"));
        set("pill", version.map_or("No version", |_| "Change version"));
        set("playLabel", if self.game.is_some() { "Stop" } else { "Play" });
        set("status", &self.status);
        set("versionStatus", &self.status);
        set("account", self.account.as_deref().unwrap_or("Not signed in"));
        let minutes = self.instance.played.as_secs() / 60;
        let played = match minutes {
            0 => None,
            1..=59 => Some(format!("Played {minutes} min")),
            _ => Some(format!("Played {} h", minutes / 60)),
        };
        set("played", played.as_deref().unwrap_or(" "));
        for row in 0..VERSION_ROWS {
            let label = match self.versions.get(row) {
                Some(v) if row == self.selected => format!("> {v}"),
                Some(v) => v.clone(),
                None => "-".into(),
            };
            set(&format!("version{row}"), &label);
        }
        for (row, instance) in self.instances.iter().take(INSTANCE_ROWS).enumerate() {
            set(&format!("instName{row}"), &instance.name);
            set(&format!("instNote{row}"), instance.version.as_deref().unwrap_or("Latest"));
        }
        if !self.log.is_empty() {
            let lines: Vec<&str> = self.log.iter().map(String::as_str).collect();
            set("log", &lines.join("\n"));
        }
        attribute(canvas, "played", "visible", if played.is_some() { "true" } else { "false" });
        for row in 0..INSTANCE_ROWS {
            let id = format!("inst{row}");
            let instance = self.instances.get(row);
            attribute(canvas, &id, "visible", if instance.is_some() { "true" } else { "false" });
            let chosen = instance.is_some_and(|i| i.id == self.instance.id);
            attribute(canvas, &id, "background", if chosen { "#6b4bff80" } else { "#00000000" });
            attribute(canvas, &id, "borderColor", if chosen { "#6b4bff" } else { "#00000000" });
        }
        for page in PAGES {
            // A sharp shadow on the opaque tab is its bottom border.
            let line = if page == self.page { "0 2 0 -1 #6b4bff" } else { "none" };
            attribute(canvas, &format!("tab_{page}"), "shadow", line);
        }
        let shown = match self.page {
            "home" | "versions" => self.page,
            _ => "other",
        };
        for page in ["home", "versions", "other"] {
            let visible = if page == shown { "true" } else { "false" };
            attribute(canvas, &format!("page_{page}"), "visible", visible);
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
        .ok_or("Pincel-Horizon needs game files: install and prepare a version first")?;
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
                    self.instances = instances::list();
                    self.fetch_releases();
                }
                "create" | "edit" | "account" | "installed" | "worlds" | "saved" | "packs"
                | "shaders" | "shots" => self.status = "Not ported to Pincel yet".into(),
                "log" => {}
                name => {
                    let row = |prefix| name.strip_prefix(prefix).and_then(|n: &str| n.parse().ok());
                    if let Some(page) = PAGES.into_iter().find(|page| *page == name) {
                        self.page = page;
                    } else if let Some(row) = row("inst") {
                        self.select_instance(row);
                    } else if let Some(row) = row("pick") {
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
            if let Err(error) = load(canvas) {
                eprintln!("Pincel-Horizon: the layout is wrong: {error}");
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
        title: "Pincel-Horizon Launcher".into(),
        width: 960.0,
        height: 640.0,
        background: pincel_core::style::Color {
            r: 30,
            g: 30,
            b: 30,
            a: 1.0,
        },
    };
    let app = Main {
        launcher: Launcher::new(),
        loaded: false,
    };
    if let Err(error) = pincel_window::run(options, app) {
        eprintln!("Pincel-Horizon: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> Canvas {
        let mut canvas = Canvas::new();
        load(&mut canvas).unwrap();
        (canvas.width, canvas.height) = (960, 640);
        canvas
    }

    #[test]
    fn the_layout_loads_and_has_what_the_launcher_writes_to() {
        let canvas = loaded();
        let ids = [
            "instance", "selected", "played", "pill", "playLabel", "status", "versionStatus",
            "account", "log", "page_home", "page_versions", "page_other",
        ];
        let versions = (0..VERSION_ROWS).map(|i| format!("version{i}"));
        let rows = (0..INSTANCE_ROWS)
            .flat_map(|i| ["inst", "instName", "instNote"].map(|p| format!("{p}{i}")));
        let marks = PAGES.map(|page| format!("tab_{page}"));
        for id in ids.map(String::from).into_iter().chain(versions).chain(rows).chain(marks) {
            assert!(canvas.root.find(&id).is_some(), "{id}");
        }
    }

    #[test]
    fn the_main_panel_scrolls_when_the_logs_are_long() {
        let mut canvas = loaded();
        canvas.height = 400;
        let lines = vec!["[Render thread/INFO]: a line of game output"; LOG_ROWS].join("\n");
        canvas.root.find_mut("log").unwrap().set_text(&lines);
        let _ = canvas.draw_command_frame();
        let main = canvas.root.find("main").unwrap();
        assert!(main.scroll.max_y > 0, "height {} of 400", main.rect.h);
    }

    /// Writes what the launcher would show to the file named by `LAUNCHER_SHOT`.
    #[test]
    fn screenshot() {
        let Some(path) = std::env::var_os("LAUNCHER_SHOT") else {
            return;
        };
        let mut canvas = loaded();
        canvas.background = pincel_core::style::Color { r: 30, g: 30, b: 30, a: 1.0 };
        let mut launcher = Launcher::new();
        launcher.log.extend(
            (0..12).map(|i| format!("[10:19:{i:02}] [Render thread/INFO]: Horizon renderer: device ready")),
        );
        launcher.show(&mut canvas);
        let _ = canvas.draw_command_frame();
        for id in ["tab_home", "tab_mods", "tab_servers", "tab_versions", "tab_settings"] {
            let r = canvas.root.find(id).unwrap().rect;
            println!("{id}: {} {} {}x{}", r.x, r.y, r.w, r.h);
        }
        let texture = canvas.draw();
        image::save_buffer(path, &texture.data, texture.width, texture.height, image::ColorType::Rgba8)
            .unwrap();
    }
}

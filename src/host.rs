//! Complete Gizlet OS Host Proxy client (`GIZLET_HOST_SOCK`) covering all 8 permissions
//! and all 28 JSON-line RPC methods, plus a standalone preview backend for local demos
//! and screenshot capture.

use crate::i18n::Lang;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, Lines, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const ENV_SOCK: &str = "GIZLET_HOST_SOCK";
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostError {
    pub code: String,
    pub message: String,
    pub permission: Option<String>,
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for HostError {}

impl HostError {
    fn gone() -> Self {
        Self {
            code: "io_error".into(),
            message: "host proxy connection closed".into(),
            permission: None,
        }
    }

    pub fn denied(perm: &str) -> Self {
        Self {
            code: "permission_denied".into(),
            message: format!("permission {perm} is not granted"),
            permission: Some(perm.into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Launcher,
    Preview,
    App,
    Setup,
}

impl RunMode {
    pub fn parse(s: &str) -> Self {
        match s {
            "launcher" => Self::Launcher,
            "preview" => Self::Preview,
            "setup" => Self::Setup,
            _ => Self::App,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Preview => "preview",
            Self::App => "app",
            Self::Setup => "setup",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub language: String,
    pub theme: String,
    pub swap_ab: bool,
    pub clock_24h: bool,
    pub battery_percent: bool,
    pub ui_sounds: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: "default".into(),
            name: "Player".into(),
            language: "en".into(),
            theme: "dark".into(),
            swap_ab: false,
            clock_24h: true,
            battery_percent: true,
            ui_sounds: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ReturnContext {
    pub reason: String,
    pub app_id: String,
    pub duration_secs: u64,
    pub exit_code: i64,
    pub backgrounded: bool,
}

#[derive(Clone, Debug)]
pub struct Hello {
    pub version: u64,
    pub mode: RunMode,
    pub kids_mode: bool,
    pub capabilities: BTreeSet<String>,
    pub profile: Profile,
    pub return_context: Option<ReturnContext>,
}

impl Hello {
    pub fn parse(v: &Value) -> Self {
        let capabilities = v["capabilities"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let p = &v["profile"];
        let profile = Profile {
            id: p["id"].as_str().unwrap_or("default").into(),
            name: p["name"].as_str().unwrap_or("Player").into(),
            language: p["language"].as_str().unwrap_or("en").into(),
            theme: p["theme"].as_str().unwrap_or("dark").into(),
            swap_ab: p["swap_ab"].as_bool().unwrap_or(false),
            clock_24h: p["clock_24h"].as_bool().unwrap_or(true),
            battery_percent: p["battery_percent"].as_bool().unwrap_or(true),
            ui_sounds: p["ui_sounds"].as_bool().unwrap_or(true),
        };
        let return_context =
            v.get("return_context")
                .filter(|x| x.is_object())
                .map(|rc| ReturnContext {
                    reason: rc["reason"].as_str().unwrap_or_default().into(),
                    app_id: rc["app_id"].as_str().unwrap_or_default().into(),
                    duration_secs: rc["duration_secs"].as_u64().unwrap_or(0),
                    exit_code: rc["exit_code"].as_i64().unwrap_or(0),
                    backgrounded: rc["backgrounded"].as_bool().unwrap_or(false),
                });
        Self {
            version: v["version"].as_u64().unwrap_or(1),
            mode: RunMode::parse(v["mode"].as_str().unwrap_or("app")),
            kids_mode: v["kids_mode"].as_bool().unwrap_or(false),
            capabilities,
            profile,
            return_context,
        }
    }

    pub fn can(&self, perm: &str) -> bool {
        self.capabilities.contains(perm)
    }

    /// Fallback greeting used when launched directly without `GIZLET_HOST_SOCK`
    /// (for example, opened from Apps before permissions are granted or before
    /// setting Banana Style Launcher as the profile's home screen).
    pub fn unconnected() -> Self {
        let env_lang = std::env::var("GIZLET_LANG")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "en".into());
        let env_swap = std::env::var("GIZLET_SWAP_AB").as_deref() == Ok("1");
        Self {
            version: 1,
            mode: RunMode::Setup,
            kids_mode: false,
            capabilities: BTreeSet::new(),
            profile: Profile {
                id: "default".into(),
                name: "Player".into(),
                language: env_lang,
                theme: "dark".into(),
                swap_ab: env_swap,
                clock_24h: true,
                battery_percent: true,
                ui_sounds: true,
            },
            return_context: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AppInfo {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub localized_name: Option<String>,
    pub category: String,
    pub platform: String,
    pub tags: Vec<String>,
    pub version: String,
    pub icon_path: Option<String>,
    pub color: Option<String>,
    pub background: Vec<String>,
    pub running: bool,
    pub last_played_at: Option<u64>,
    pub installed_at: Option<u64>,
    pub has_update: bool,
    pub is_self: bool,
}

impl AppInfo {
    pub fn parse(v: &Value) -> Option<Self> {
        let id = v["id"].as_str()?.to_string();
        let name = v["name"].as_str().unwrap_or(&id).to_string();
        let localized_name = v["localized_name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let tags = v["tags"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let background = v["background"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            id,
            kind: v["kind"].as_str().unwrap_or("app").into(),
            name,
            localized_name,
            category: v["category"].as_str().unwrap_or("app").into(),
            platform: v["platform"].as_str().unwrap_or("native").into(),
            tags,
            version: v["version"].as_str().unwrap_or_default().into(),
            icon_path: v["icon_path"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            color: v["color"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            background,
            running: v["running"].as_bool().unwrap_or(false),
            last_played_at: v["last_played_at"].as_u64(),
            installed_at: v["installed_at"].as_u64(),
            has_update: v["has_update"].as_bool().unwrap_or(false),
            is_self: v["is_self"].as_bool().unwrap_or(false),
        })
    }

    pub fn display_name(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => self.localized_name.as_deref().unwrap_or(&self.name),
            Lang::En => &self.name,
        }
    }

    pub fn is_service(&self) -> bool {
        self.kind == "service"
    }

    pub fn is_game(&self) -> bool {
        !self.is_service() && self.category == "game"
    }

    pub fn supports_background_audio(&self) -> bool {
        self.background.iter().any(|b| b == "audio")
    }
}

#[derive(Clone, Debug, Default)]
pub struct NowPlaying {
    pub id: String,
    pub source: String,
    pub title: String,
    pub subtitle: String,
    pub album: String,
    pub art_path: Option<String>,
    pub playing: bool,
    pub background: bool,
    pub music_volume: u8,
    pub commands: Vec<String>,
}

impl NowPlaying {
    pub fn parse(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let id = v["id"].as_str()?.to_string();
        let commands = v["commands"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            id,
            source: v["source"].as_str().unwrap_or("app").into(),
            title: v["title"].as_str().unwrap_or_default().into(),
            subtitle: v["subtitle"].as_str().unwrap_or_default().into(),
            album: v["album"].as_str().unwrap_or_default().into(),
            art_path: v["art_path"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            playing: v["playing"].as_bool().unwrap_or(false),
            background: v["background"].as_bool().unwrap_or(false),
            music_volume: v["music_volume"].as_u64().unwrap_or(80).min(100) as u8,
            commands,
        })
    }
}

#[derive(Clone, Debug)]
pub struct DeviceStatus {
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub network_online: bool,
    pub network_kind: Option<String>,
    pub network_signal: Option<u8>,
    pub usb_sharing: bool,
    pub bluetooth_connected: u64,
    pub volume: u8,
    pub muted: bool,
    pub audio_output: String,
    pub brightness: u8,
    pub now_playing: Option<NowPlaying>,
}

impl Default for DeviceStatus {
    fn default() -> Self {
        Self {
            battery_percent: None,
            battery_charging: false,
            network_online: false,
            network_kind: None,
            network_signal: None,
            usb_sharing: false,
            bluetooth_connected: 0,
            volume: 60,
            muted: false,
            audio_output: "speaker".into(),
            brightness: 70,
            now_playing: None,
        }
    }
}

impl DeviceStatus {
    pub fn parse(v: &Value) -> Self {
        let mut s = Self::default();
        s.apply_partial(v, true);
        s
    }

    /// Merges a `status.changed` event into the current status, preserving `now_playing`
    /// unless `include_now_playing` is set (as in `status.get`).
    pub fn apply_partial(&mut self, v: &Value, include_now_playing: bool) {
        if let Some(b) = v.get("battery").filter(|x| x.is_object()) {
            self.battery_percent = b["percent"].as_u64().map(|p| p.min(100) as u8);
            self.battery_charging = b["charging"].as_bool().unwrap_or(false);
        }
        if let Some(n) = v.get("network").filter(|x| x.is_object()) {
            self.network_online = n["online"].as_bool().unwrap_or(false);
            self.network_kind = n["kind"].as_str().map(str::to_string);
            self.network_signal = n["signal"].as_u64().map(|p| p.min(100) as u8);
            self.usb_sharing = n["usb_sharing"].as_bool().unwrap_or(false);
        }
        if let Some(bt) = v.get("bluetooth").filter(|x| x.is_object()) {
            self.bluetooth_connected = bt["connected"].as_u64().unwrap_or(0);
        }
        if let Some(a) = v.get("audio").filter(|x| x.is_object()) {
            if let Some(vol) = a["volume"].as_u64() {
                self.volume = vol.min(100) as u8;
            }
            self.muted = a["muted"].as_bool().unwrap_or(false);
            if let Some(out) = a["output"].as_str() {
                self.audio_output = out.into();
            }
        }
        if let Some(br) = v["brightness"].as_u64() {
            self.brightness = br.clamp(5, 100) as u8;
        }
        if include_now_playing {
            self.now_playing = v.get("now_playing").and_then(NowPlaying::parse);
        }
    }
}

#[derive(Clone, Debug)]
pub struct DownloadJob {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub active: bool,
    pub removing: bool,
    pub can_cancel: bool,
    pub stage: Option<String>,
    pub done: u64,
    pub total: u64,
}

impl DownloadJob {
    pub fn parse_list(v: &Value) -> Vec<Self> {
        v["jobs"]
            .as_array()
            .or_else(|| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|j| {
                        let id = j["id"].as_str()?.to_string();
                        let prog = &j["progress"];
                        Some(Self {
                            id: id.clone(),
                            name: j["name"].as_str().unwrap_or(&id).into(),
                            repo: j["repo"].as_str().unwrap_or_default().into(),
                            active: j["active"].as_bool().unwrap_or(false),
                            removing: j["removing"].as_bool().unwrap_or(false),
                            can_cancel: j["can_cancel"].as_bool().unwrap_or(true),
                            stage: prog["stage"].as_str().map(str::to_string),
                            done: prog["done"].as_u64().unwrap_or(0),
                            total: prog["total"].as_u64().unwrap_or(0),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub struct ExternalVolume {
    pub id: String,
    pub mount: String,
    pub fs: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct FsEntry {
    pub name: String,
    pub kind: String,
    pub size: Option<u64>,
    pub modified: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SaveEntry {
    pub app_id: String,
    pub name: String,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone, Debug, Default)]
pub struct StorageReport {
    pub data_total: u64,
    pub data_free: u64,
    pub apps: Vec<(String, u64)>,
    pub runtimes: Vec<(String, u64)>,
}

#[derive(Clone, Debug)]
pub enum HostEvent {
    StatusChanged(Value),
    DownloadsChanged(Vec<DownloadJob>),
    NowPlayingChanged(Option<NowPlaying>),
    SessionHandoff { next: Value, grace_ms: u64 },
    Closed,
}

enum WireMessage {
    Answer {
        id: u64,
        result: Result<Value, HostError>,
    },
    Event {
        event: String,
        data: Value,
    },
    Closed,
}

/// Real Unix-socket connection to Gizlet OS's host proxy (`GIZLET_HOST_SOCK`).
pub struct SocketHost {
    pub hello: Hello,
    writer: UnixStream,
    next_id: u64,
    incoming: Receiver<WireMessage>,
    pending: Vec<HostEvent>,
}

impl SocketHost {
    pub fn connect(path: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect(path)?;
        let mut lines = BufReader::new(stream.try_clone()?).lines();
        let first = lines
            .next()
            .ok_or_else(|| io::Error::other("host proxy closed before hello"))??;
        let hello_val: Value = serde_json::from_str(&first).map_err(io::Error::other)?;
        if hello_val["type"] != "hello" {
            return Err(io::Error::other(format!(
                "expected hello from host proxy, got {first}"
            )));
        }
        let hello = Hello::parse(&hello_val);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || read_loop(lines, tx));
        Ok(Self {
            hello,
            writer: stream,
            next_id: 1,
            incoming: rx,
            pending: Vec::new(),
        })
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, HostError> {
        let id = self.next_id;
        self.next_id += 1;
        let req = json!({ "id": id, "method": method, "params": params });
        writeln!(self.writer, "{req}").map_err(|_| HostError::gone())?;
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.incoming.recv_timeout(left) {
                Ok(WireMessage::Answer {
                    id: answered,
                    result,
                }) if answered == id => return result,
                Ok(WireMessage::Answer { .. }) => {}
                Ok(WireMessage::Event { event, data }) => {
                    if let Some(ev) = parse_event(&event, data) {
                        self.pending.push(ev);
                    }
                }
                Ok(WireMessage::Closed) | Err(RecvTimeoutError::Disconnected) => {
                    return Err(HostError::gone());
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(HostError {
                        code: "io_error".into(),
                        message: format!("{method} timed out"),
                        permission: None,
                    });
                }
            }
        }
    }

    pub fn events(&mut self) -> Vec<HostEvent> {
        let mut out = std::mem::take(&mut self.pending);
        while let Ok(msg) = self.incoming.try_recv() {
            match msg {
                WireMessage::Event { event, data } => {
                    if let Some(ev) = parse_event(&event, data) {
                        out.push(ev);
                    }
                }
                WireMessage::Closed => out.push(HostEvent::Closed),
                WireMessage::Answer { .. } => {}
            }
        }
        out
    }
}

fn parse_event(event: &str, data: Value) -> Option<HostEvent> {
    match event {
        "status.changed" => Some(HostEvent::StatusChanged(data)),
        "downloads.changed" => Some(HostEvent::DownloadsChanged(DownloadJob::parse_list(&data))),
        "now_playing.changed" => Some(HostEvent::NowPlayingChanged(NowPlaying::parse(&data))),
        "session.handoff" => Some(HostEvent::SessionHandoff {
            next: data["next"].clone(),
            grace_ms: data["grace_ms"].as_u64().unwrap_or(1500),
        }),
        _ => None,
    }
}

fn read_loop(lines: Lines<BufReader<UnixStream>>, tx: Sender<WireMessage>) {
    for line in lines {
        let Ok(line) = line else { break };
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let msg = if val["type"] == "event" {
            WireMessage::Event {
                event: val["event"].as_str().unwrap_or_default().into(),
                data: val["data"].clone(),
            }
        } else if let Some(id) = val["id"].as_u64() {
            let result = if val["ok"] == true {
                Ok(val["result"].clone())
            } else {
                let err = &val["error"];
                Err(HostError {
                    code: err["code"].as_str().unwrap_or("internal").into(),
                    message: err["message"].as_str().unwrap_or("request failed").into(),
                    permission: err["permission"].as_str().map(str::to_string),
                })
            };
            WireMessage::Answer { id, result }
        } else {
            continue;
        };
        if tx.send(msg).is_err() {
            return;
        }
    }
    let _ = tx.send(WireMessage::Closed);
}

/// Standalone local backend used exclusively for `--demo` / `--capture` previews
/// when no `GIZLET_HOST_SOCK` is provided.
pub struct StandaloneHost {
    pub hello: Hello,
    apps: Vec<AppInfo>,
    status: DeviceStatus,
    downloads: Vec<DownloadJob>,
}

impl StandaloneHost {
    pub fn new(lang: &str) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1_797_500_000, |d| d.as_secs());
        let caps: BTreeSet<String> = [
            "apps.read",
            "apps.launch",
            "status.read",
            "system.open",
            "device.control",
            "fs.external",
            "saves.manage",
            "packages.manage",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let hello = Hello {
            version: 1,
            mode: RunMode::Launcher,
            kids_mode: false,
            capabilities: caps,
            profile: Profile {
                id: "default".into(),
                name: "Player".into(),
                language: lang.into(),
                theme: "dark".into(),
                swap_ab: false,
                clock_24h: true,
                battery_percent: true,
                ui_sounds: true,
            },
            return_context: None,
        };
        let mk = |id: &str,
                  kind: &str,
                  name: &str,
                  zh: &str,
                  cat: &str,
                  plat: &str,
                  ver: &str,
                  color: &str,
                  played_ago: Option<u64>,
                  update: bool,
                  bg: bool,
                  running: bool| AppInfo {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            localized_name: Some(zh.into()),
            category: cat.into(),
            platform: plat.into(),
            tags: Vec::new(),
            version: ver.into(),
            icon_path: None,
            color: Some(color.into()),
            background: if bg { vec!["audio".into()] } else { Vec::new() },
            running,
            last_played_at: played_ago.map(|d| now.saturating_sub(d)),
            installed_at: Some(now.saturating_sub(86_400 * 5)),
            has_update: update,
            is_self: false,
        };
        let apps = vec![
            mk(
                "io.gizlet.overeaten",
                "app",
                "Overeaten",
                "吃吃吃",
                "game",
                "native",
                "1.4.0",
                "#c8553d",
                Some(1_200),
                false,
                false,
                false,
            ),
            mk(
                "io.gizlet.rustcraft",
                "app",
                "Rustcraft",
                "方块世界",
                "game",
                "native",
                "0.9.2",
                "#4b8b5b",
                Some(5_400),
                true,
                false,
                false,
            ),
            mk(
                "io.gizlet.little-prince",
                "app",
                "The Little Prince",
                "小王子",
                "game",
                "native",
                "1.1.0",
                "#d49b38",
                Some(43_200),
                false,
                false,
                false,
            ),
            mk(
                "io.gizlet.supertux",
                "app",
                "SuperTux",
                "超级企鹅",
                "game",
                "port",
                "0.6.3",
                "#3d8ec4",
                Some(86_400),
                false,
                false,
                false,
            ),
            mk(
                "io.gizlet.pocket-rally",
                "app",
                "Pocket Rally",
                "口袋拉力",
                "game",
                "gba",
                "1.0.0",
                "#8b6ad8",
                Some(172_800),
                false,
                false,
                false,
            ),
            mk(
                "io.gizlet.star-knight",
                "app",
                "Star Knight",
                "星之骑士",
                "game",
                "nes",
                "1.0.0",
                "#e25a5a",
                Some(259_200),
                false,
                false,
                false,
            ),
            mk(
                "io.gizlet.sky-drift",
                "app",
                "Sky Drift",
                "云端漂移",
                "game",
                "psp",
                "1.0.0",
                "#5c86e0",
                None,
                false,
                false,
                false,
            ),
            mk(
                "io.gizlet.live",
                "app",
                "Gizlet Live",
                "Gizlet 直播电台",
                "app",
                "native",
                "0.9.1",
                "#7a5ce0",
                Some(300),
                true,
                true,
                true,
            ),
            mk(
                "io.gizlet.bud-office",
                "app",
                "Bud Office",
                "小芽办公室",
                "app",
                "native",
                "0.5.0",
                "#3d9e9a",
                Some(9_000),
                false,
                false,
                false,
            ),
            mk(
                "io.gizlet.models-viewer",
                "app",
                "3D Models Viewer",
                "3D 模型浏览",
                "app",
                "native",
                "0.3.2",
                "#2eabc8",
                None,
                false,
                false,
                false,
            ),
            mk(
                "io.gizlet.tailscale",
                "service",
                "Tailscale",
                "Tailscale",
                "network",
                "native",
                "1.80.0",
                "#4a9fe0",
                None,
                false,
                false,
                true,
            ),
        ];
        let status = DeviceStatus {
            battery_percent: Some(86),
            battery_charging: false,
            network_online: true,
            network_kind: Some("wifi".into()),
            network_signal: Some(88),
            usb_sharing: false,
            bluetooth_connected: 1,
            volume: 65,
            muted: false,
            audio_output: "speaker".into(),
            brightness: 75,
            now_playing: Some(NowPlaying {
                id: "io.gizlet.live".into(),
                source: "app".into(),
                title: "Pocket Lo-Fi FM".into(),
                subtitle: "Gizlet Night Radio".into(),
                album: "Handheld Sessions".into(),
                art_path: None,
                playing: true,
                background: true,
                music_volume: 80,
                commands: vec![
                    "play".into(),
                    "pause".into(),
                    "next".into(),
                    "previous".into(),
                    "stop".into(),
                ],
            }),
        };
        let downloads = vec![DownloadJob {
            id: "io.gizlet.tanks-of-freedom-ii".into(),
            name: "Tanks of Freedom II".into(),
            repo: "github.com/gizlet/tanks-of-freedom-ii".into(),
            active: true,
            removing: false,
            can_cancel: true,
            stage: Some("downloading".into()),
            done: 18_400_000,
            total: 26_500_000,
        }];
        Self {
            hello,
            apps,
            status,
            downloads,
        }
    }
}

/// Unified host proxy facade used by the entire launcher.
pub enum HostClient {
    Socket(Box<SocketHost>),
    Standalone(Box<StandaloneHost>),
    Unconnected {
        hello: Box<Hello>,
        reason: Option<String>,
    },
}

impl HostClient {
    pub fn from_env() -> Option<io::Result<Self>> {
        let path = std::env::var_os(ENV_SOCK).filter(|p| !p.is_empty())?;
        Some(SocketHost::connect(Path::new(&path)).map(|h| Self::Socket(Box::new(h))))
    }

    pub fn standalone(lang: &str) -> Self {
        Self::Standalone(Box::new(StandaloneHost::new(lang)))
    }

    pub fn unconnected(reason: Option<String>) -> Self {
        Self::Unconnected {
            hello: Box::new(Hello::unconnected()),
            reason,
        }
    }

    pub fn is_standalone(&self) -> bool {
        matches!(self, Self::Standalone(_))
    }

    pub fn is_unconnected(&self) -> bool {
        matches!(self, Self::Unconnected { .. })
    }

    pub fn unconnected_reason(&self) -> Option<&str> {
        match self {
            Self::Unconnected { reason, .. } => reason.as_deref(),
            _ => None,
        }
    }

    pub fn hello(&self) -> &Hello {
        match self {
            Self::Socket(h) => &h.hello,
            Self::Standalone(s) => &s.hello,
            Self::Unconnected { hello, .. } => hello,
        }
    }

    pub fn can(&self, perm: &str) -> bool {
        self.hello().can(perm)
    }

    pub fn mode(&self) -> RunMode {
        self.hello().mode
    }

    pub fn kids_mode(&self) -> bool {
        self.hello().kids_mode
    }

    pub fn events(&mut self) -> Vec<HostEvent> {
        match self {
            Self::Socket(h) => h.events(),
            Self::Standalone(_) | Self::Unconnected { .. } => Vec::new(),
        }
    }

    pub fn apps_list(
        &mut self,
        include_services: bool,
        include_self: bool,
    ) -> Result<Vec<AppInfo>, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call(
                    "apps.list",
                    json!({ "include_services": include_services, "include_self": include_self }),
                )?;
                Ok(res["apps"]
                    .as_array()
                    .map(|arr| arr.iter().filter_map(AppInfo::parse).collect())
                    .unwrap_or_default())
            }
            Self::Standalone(s) => Ok(s
                .apps
                .iter()
                .filter(|a| include_services || !a.is_service())
                .filter(|a| include_self || !a.is_self)
                .cloned()
                .collect()),
            Self::Unconnected { .. } => Err(HostError::denied("apps.read")),
        }
    }

    pub fn apps_launch(&mut self, id: &str, args: &[String]) -> Result<bool, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("apps.launch", json!({ "id": id, "args": args }))?;
                Ok(must_exit(&res))
            }
            Self::Standalone(_) => Ok(false),
            Self::Unconnected { .. } => Err(HostError::denied("apps.launch")),
        }
    }

    pub fn apps_resume(&mut self, id: &str) -> Result<bool, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("apps.resume", json!({ "id": id }))?;
                Ok(must_exit(&res))
            }
            Self::Standalone(_) => Ok(false),
            Self::Unconnected { .. } => Err(HostError::denied("apps.launch")),
        }
    }

    pub fn status_get(&mut self) -> Result<DeviceStatus, HostError> {
        match self {
            Self::Socket(h) => h
                .call("status.get", json!({}))
                .map(|v| DeviceStatus::parse(&v)),
            Self::Standalone(s) => Ok(s.status.clone()),
            Self::Unconnected { .. } => Err(HostError::denied("status.read")),
        }
    }

    pub fn downloads_list(&mut self) -> Result<Vec<DownloadJob>, HostError> {
        match self {
            Self::Socket(h) => h
                .call("downloads.list", json!({}))
                .map(|v| DownloadJob::parse_list(&v)),
            Self::Standalone(s) => Ok(s.downloads.clone()),
            Self::Unconnected { .. } => Err(HostError::denied("status.read")),
        }
    }

    pub fn system_open(&mut self, target: &str) -> Result<bool, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("system.open", json!({ "target": target }))?;
                Ok(must_exit(&res))
            }
            Self::Standalone(_) => Ok(false),
            Self::Unconnected { .. } => Err(HostError::denied("system.open")),
        }
    }

    pub fn set_volume(&mut self, percent: u8) -> Result<u8, HostError> {
        let p = percent.min(100);
        match self {
            Self::Socket(h) => {
                let res = h.call("device.set_volume", json!({ "percent": p }))?;
                Ok(res["percent"].as_u64().unwrap_or(u64::from(p)) as u8)
            }
            Self::Standalone(s) => {
                s.status.volume = p;
                Ok(p)
            }
            Self::Unconnected { .. } => Err(HostError::denied("device.control")),
        }
    }

    pub fn set_muted(&mut self, muted: bool) -> Result<bool, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("device.set_muted", json!({ "muted": muted }))?;
                Ok(res["muted"].as_bool().unwrap_or(muted))
            }
            Self::Standalone(s) => {
                s.status.muted = muted;
                Ok(muted)
            }
            Self::Unconnected { .. } => Err(HostError::denied("device.control")),
        }
    }

    pub fn set_brightness(&mut self, percent: u8) -> Result<u8, HostError> {
        let p = percent.clamp(5, 100);
        match self {
            Self::Socket(h) => {
                let res = h.call("device.set_brightness", json!({ "percent": p }))?;
                Ok(res["percent"].as_u64().unwrap_or(u64::from(p)) as u8)
            }
            Self::Standalone(s) => {
                s.status.brightness = p;
                Ok(p)
            }
            Self::Unconnected { .. } => Err(HostError::denied("device.control")),
        }
    }

    pub fn media_command(&mut self, id: &str, command: &str) -> Result<(), HostError> {
        match self {
            Self::Socket(h) => {
                h.call("media.command", json!({ "id": id, "command": command }))?;
                Ok(())
            }
            Self::Standalone(s) => {
                if let Some(np) = &mut s.status.now_playing {
                    match command {
                        "play" => np.playing = true,
                        "pause" | "stop" => np.playing = false,
                        _ => {}
                    }
                }
                Ok(())
            }
            Self::Unconnected { .. } => Err(HostError::denied("device.control")),
        }
    }

    pub fn media_set_volume(&mut self, id: &str, percent: u8) -> Result<u8, HostError> {
        let p = percent.min(100);
        match self {
            Self::Socket(h) => {
                let res = h.call("media.set_volume", json!({ "id": id, "percent": p }))?;
                Ok(res["percent"].as_u64().unwrap_or(u64::from(p)) as u8)
            }
            Self::Standalone(s) => {
                if let Some(np) = &mut s.status.now_playing {
                    np.music_volume = p;
                }
                Ok(p)
            }
            Self::Unconnected { .. } => Err(HostError::denied("device.control")),
        }
    }

    pub fn downloads_cancel(&mut self, id: &str) -> Result<(), HostError> {
        match self {
            Self::Socket(h) => {
                h.call("downloads.cancel", json!({ "id": id }))?;
                Ok(())
            }
            Self::Standalone(s) => {
                s.downloads.retain(|j| j.id != id);
                Ok(())
            }
            Self::Unconnected { .. } => Err(HostError::denied("device.control")),
        }
    }

    pub fn power_sleep(&mut self) -> Result<(), HostError> {
        match self {
            Self::Socket(h) => {
                h.call("power.sleep", json!({}))?;
                Ok(())
            }
            Self::Standalone(_) => Ok(()),
            Self::Unconnected { .. } => Err(HostError::denied("device.control")),
        }
    }

    pub fn fs_volumes(&mut self) -> Result<Vec<ExternalVolume>, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("fs.external.volumes", json!({}))?;
                Ok(res["volumes"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| {
                                Some(ExternalVolume {
                                    id: v["id"].as_str()?.into(),
                                    mount: v["mount"].as_str().unwrap_or_default().into(),
                                    fs: v["fs"].as_str().unwrap_or("exfat").into(),
                                    total_bytes: v["total_bytes"].as_u64().unwrap_or(0),
                                    free_bytes: v["free_bytes"].as_u64().unwrap_or(0),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default())
            }
            Self::Standalone(_) => Ok(vec![ExternalVolume {
                id: "tf2".into(),
                mount: "/media/tf2".into(),
                fs: "exfat".into(),
                total_bytes: 63_864_569_856,
                free_bytes: 41_231_686_041,
            }]),
            Self::Unconnected { .. } => Err(HostError::denied("fs.external")),
        }
    }

    pub fn fs_ls(&mut self, volume: &str, path: &str) -> Result<Vec<FsEntry>, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("fs.external.ls", json!({ "volume": volume, "path": path }))?;
                Ok(res["entries"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|e| {
                                Some(FsEntry {
                                    name: e["name"].as_str()?.into(),
                                    kind: e["kind"].as_str().unwrap_or("file").into(),
                                    size: e["size"].as_u64(),
                                    modified: e["modified"].as_str().map(str::to_string),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default())
            }
            Self::Standalone(_) => {
                if path.is_empty() {
                    Ok(vec![
                        FsEntry {
                            name: "packages".into(),
                            kind: "dir".into(),
                            size: None,
                            modified: None,
                        },
                        FsEntry {
                            name: "music".into(),
                            kind: "dir".into(),
                            size: None,
                            modified: None,
                        },
                        FsEntry {
                            name: "saves".into(),
                            kind: "dir".into(),
                            size: None,
                            modified: None,
                        },
                        FsEntry {
                            name: "sample-homebrew.gzl".into(),
                            kind: "file".into(),
                            size: Some(4_820_992),
                            modified: None,
                        },
                    ])
                } else {
                    Ok(vec![FsEntry {
                        name: "readme.txt".into(),
                        kind: "file".into(),
                        size: Some(2048),
                        modified: None,
                    }])
                }
            }
            Self::Unconnected { .. } => Err(HostError::denied("fs.external")),
        }
    }

    pub fn fs_mkdir(&mut self, volume: &str, path: &str) -> Result<(), HostError> {
        match self {
            Self::Socket(h) => {
                h.call(
                    "fs.external.mkdir",
                    json!({ "volume": volume, "path": path }),
                )?;
                Ok(())
            }
            Self::Standalone(_) => Ok(()),
            Self::Unconnected { .. } => Err(HostError::denied("fs.external")),
        }
    }

    pub fn fs_rm(&mut self, volume: &str, path: &str, recursive: bool) -> Result<(), HostError> {
        match self {
            Self::Socket(h) => {
                h.call(
                    "fs.external.rm",
                    json!({ "volume": volume, "path": path, "recursive": recursive }),
                )?;
                Ok(())
            }
            Self::Standalone(_) => Ok(()),
            Self::Unconnected { .. } => Err(HostError::denied("fs.external")),
        }
    }

    pub fn saves_list(&mut self) -> Result<Vec<SaveEntry>, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("saves.list", json!({}))?;
                Ok(res["saves"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| {
                                let app_id = s["app_id"].as_str()?.to_string();
                                Some(SaveEntry {
                                    name: s["name"].as_str().unwrap_or(&app_id).into(),
                                    app_id,
                                    bytes: s["bytes"].as_u64().unwrap_or(0),
                                    files: s["files"].as_u64().unwrap_or(0),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default())
            }
            Self::Standalone(_) => Ok(vec![
                SaveEntry {
                    app_id: "io.gizlet.overeaten".into(),
                    name: "Overeaten".into(),
                    bytes: 1_245_184,
                    files: 12,
                },
                SaveEntry {
                    app_id: "io.gizlet.rustcraft".into(),
                    name: "Rustcraft".into(),
                    bytes: 18_874_368,
                    files: 146,
                },
                SaveEntry {
                    app_id: "io.gizlet.little-prince".into(),
                    name: "The Little Prince".into(),
                    bytes: 421_888,
                    files: 6,
                },
            ]),
            Self::Unconnected { .. } => Err(HostError::denied("saves.manage")),
        }
    }

    pub fn saves_export(&mut self, app_id: &str, dest_in_home: &str) -> Result<Value, HostError> {
        match self {
            Self::Socket(h) => h.call(
                "saves.export",
                json!({ "app_id": app_id, "dest_in_home": dest_in_home }),
            ),
            Self::Standalone(_) => {
                Ok(json!({ "path": dest_in_home, "bytes": 1_245_184, "files": 12 }))
            }
            Self::Unconnected { .. } => Err(HostError::denied("saves.manage")),
        }
    }

    pub fn saves_import(&mut self, app_id: &str, src_in_home: &str) -> Result<Value, HostError> {
        match self {
            Self::Socket(h) => h.call(
                "saves.import",
                json!({ "app_id": app_id, "src_in_home": src_in_home }),
            ),
            Self::Standalone(_) => Ok(json!({ "restored_files": 12, "restored_bytes": 1_245_184 })),
            Self::Unconnected { .. } => Err(HostError::denied("saves.manage")),
        }
    }

    pub fn saves_clear(&mut self, app_id: &str) -> Result<u64, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("saves.clear", json!({ "app_id": app_id }))?;
                Ok(res["cleared_bytes"].as_u64().unwrap_or(0))
            }
            Self::Standalone(_) => Ok(1_245_184),
            Self::Unconnected { .. } => Err(HostError::denied("saves.manage")),
        }
    }

    pub fn packages_storage(&mut self) -> Result<StorageReport, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("packages.storage", json!({}))?;
                let pairs = |key: &str| {
                    res[key]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| {
                                    Some((x["id"].as_str()?.into(), x["bytes"].as_u64()?))
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                };
                Ok(StorageReport {
                    data_total: res["data_total"].as_u64().unwrap_or(0),
                    data_free: res["data_free"].as_u64().unwrap_or(0),
                    apps: pairs("apps"),
                    runtimes: pairs("runtimes"),
                })
            }
            Self::Standalone(s) => Ok(StorageReport {
                data_total: 31_457_280_000,
                data_free: 19_864_223_744,
                apps: s
                    .apps
                    .iter()
                    .filter(|a| !a.is_service())
                    .enumerate()
                    .map(|(i, a)| (a.id.clone(), 38_000_000 + (i as u64) * 14_500_000))
                    .collect(),
                runtimes: vec![
                    ("io.gizlet.runtime-rag".into(), 3_500_000),
                    ("io.gizlet.runtime-ppsspp".into(), 24_800_000),
                ],
            }),
            Self::Unconnected { .. } => Err(HostError::denied("packages.manage")),
        }
    }

    pub fn packages_install_local(
        &mut self,
        source: &str,
        volume: Option<&str>,
        path: &str,
    ) -> Result<Value, HostError> {
        match self {
            Self::Socket(h) => {
                let params = match volume {
                    Some(v) => json!({ "source": source, "volume": v, "path": path }),
                    None => json!({ "source": source, "path": path }),
                };
                h.call("packages.install_local", params)
            }
            Self::Standalone(_) => Ok(json!({ "id": "dev.example.homebrew", "version": "1.0.0" })),
            Self::Unconnected { .. } => Err(HostError::denied("packages.manage")),
        }
    }

    pub fn packages_uninstall(&mut self, id: &str) -> Result<Vec<String>, HostError> {
        match self {
            Self::Socket(h) => {
                let res = h.call("packages.uninstall", json!({ "id": id }))?;
                Ok(res["removed_runtimes"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default())
            }
            Self::Standalone(s) => {
                s.apps.retain(|a| a.id != id);
                Ok(Vec::new())
            }
            Self::Unconnected { .. } => Err(HostError::denied("packages.manage")),
        }
    }
}

pub fn must_exit(answer: &Value) -> bool {
    answer["handoff"]
        .as_str()
        .is_some_and(|word| word.starts_with("exit_to_"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn socket_host_speaks_json_lines_and_queues_events() {
        let dir = std::env::temp_dir().join(format!("banana-host-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("host.sock");
        let listener = UnixListener::bind(&sock).unwrap();

        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            writeln!(
                stream,
                "{}",
                json!({
                    "type": "hello",
                    "version": 1,
                    "mode": "launcher",
                    "kids_mode": false,
                    "capabilities": ["apps.read", "apps.launch", "status.read"],
                    "profile": { "id": "p1", "name": "Idy", "language": "zh-CN", "theme": "dark", "swap_ab": false, "clock_24h": true, "battery_percent": true, "ui_sounds": true },
                    "return_context": { "reason": "app_exit", "app_id": "io.gizlet.overeaten", "duration_secs": 42, "exit_code": 0, "backgrounded": false }
                })
            )
            .unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let req: Value = serde_json::from_str(&line).unwrap();
            // Send an event before answering to verify pending event queueing.
            writeln!(
                stream,
                "{}",
                json!({ "type": "event", "event": "status.changed", "data": { "battery": { "percent": 77, "charging": true } } })
            )
            .unwrap();
            writeln!(
                stream,
                "{}",
                json!({ "id": req["id"], "ok": true, "result": { "apps": [{ "id": "io.gizlet.overeaten", "kind": "app", "name": "Overeaten", "localized_name": "吃吃吃", "category": "game", "platform": "native" }] } })
            )
            .unwrap();
            line.clear();
            reader.read_line(&mut line).unwrap();
            let req2: Value = serde_json::from_str(&line).unwrap();
            writeln!(
                stream,
                "{}",
                json!({ "id": req2["id"], "ok": true, "result": { "handoff": "exit_to_run" } })
            )
            .unwrap();
        });

        let mut client = HostClient::Socket(Box::new(SocketHost::connect(&sock).unwrap()));
        assert_eq!(client.mode(), RunMode::Launcher);
        assert!(client.can("apps.read"));
        assert!(!client.can("fs.external"));
        assert_eq!(
            client
                .hello()
                .return_context
                .as_ref()
                .map(|r| r.app_id.as_str()),
            Some("io.gizlet.overeaten")
        );

        let apps = client.apps_list(true, false).unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].display_name(Lang::ZhCn), "吃吃吃");

        let events = client.events();
        assert_eq!(events.len(), 1);
        let mut status = DeviceStatus::default();
        if let HostEvent::StatusChanged(v) = &events[0] {
            status.apply_partial(v, false);
        }
        assert_eq!(status.battery_percent, Some(77));
        assert!(status.battery_charging);

        assert!(client.apps_launch("io.gizlet.overeaten", &[]).unwrap());
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

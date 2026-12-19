//! Public Gizlet Store catalog client, persistent handheld icon cache, and
//! broker-backed streaming Store install/upgrade helpers.
//!
//! Resolves the active Store origin via `gizlet network site` (falling back to
//! `GIZLET_MIRROR` or `https://gizlet.io`) and fetches listed apps & icons with
//! `curl` so the launcher carries no TLS stack of its own.

use crate::host::gizlet_cli;
use crate::i18n::Lang;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StoreTab {
    #[default]
    All,
    Games,
    Apps,
    Updates,
}

impl StoreTab {
    pub const ALL: [Self; 4] = [Self::All, Self::Games, Self::Apps, Self::Updates];

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let i = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::All => lang.t("All", "全部"),
            Self::Games => lang.t("Games", "游戏"),
            Self::Apps => lang.t("Apps", "应用"),
            Self::Updates => lang.t("Updates", "可更新"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StorePick {
    pub id: String,
    pub repo: String,
    pub name: String,
    pub zh_name: Option<String>,
    pub description: String,
    pub zh_description: Option<String>,
    pub category: String,
    pub platform: String,
    pub color: Option<String>,
    pub version: String,
    pub icon_url: Option<String>,
    pub cached_icon_path: Option<String>,
}

impl StorePick {
    pub fn display_name(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => self.zh_name.as_deref().unwrap_or(&self.name),
            Lang::En => &self.name,
        }
    }

    pub fn display_desc(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => self.zh_description.as_deref().unwrap_or(&self.description),
            Lang::En => &self.description,
        }
    }

    pub fn is_game(&self) -> bool {
        self.category.eq_ignore_ascii_case("game")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreActionResult {
    Installed { label: String },
    Deferred { label: String },
    Failed { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreActionUpdate {
    Progress { label: String, detail: String },
    Done(StoreActionResult),
}

pub fn site() -> String {
    Command::new(gizlet_cli())
        .args(["network", "site"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|text| text.trim().to_string())
        .filter(|origin| origin.starts_with("https://") || origin.starts_with("http://"))
        .or_else(|| {
            std::env::var("GIZLET_MIRROR")
                .ok()
                .filter(|origin| !origin.is_empty())
        })
        .unwrap_or_else(|| "https://gizlet.io".into())
}

pub fn icon_cache_dir() -> Option<PathBuf> {
    if let Some(save) = std::env::var_os("GIZLET_SAVE_DIR").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(save).join("icon-cache"));
    }
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|p| !p.is_empty()) {
        return Some(
            PathBuf::from(xdg)
                .join("banana-style-launcher")
                .join("icons"),
        );
    }
    std::env::var_os("HOME").filter(|p| !p.is_empty()).map(|h| {
        PathBuf::from(h)
            .join(".cache")
            .join("banana-style-launcher")
            .join("icons")
    })
}

fn safe_cache_filename(id: &str) -> String {
    let clean: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{}.png", if clean.is_empty() { "app" } else { &clean })
}

/// Returns the local cached PNG path for a Store app ID if already downloaded and valid.
pub fn cached_icon_for(id: &str) -> Option<String> {
    let path = icon_cache_dir()?.join(safe_cache_filename(id));
    is_valid_png(&path).then(|| path.to_string_lossy().into_owned())
}

fn is_valid_png(path: &std::path::Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    bytes.len() > 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

/// Downloads a Store app's lightweight icon into `icon_cache_dir()` atomically.
/// Returns the local PNG path on success or cache hit.
pub fn download_pick_icon(id: &str, url: &str) -> Option<String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let dir = icon_cache_dir()?;
    let target = dir.join(safe_cache_filename(id));
    if is_valid_png(&target) {
        return Some(target.to_string_lossy().into_owned());
    }
    std::fs::create_dir_all(&dir).ok()?;
    let tmp = target.with_extension(format!("png.tmp.{}", std::process::id()));
    let ok = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "8",
            "-o",
            &tmp.to_string_lossy(),
            url,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok && is_valid_png(&tmp) && std::fs::rename(&tmp, &target).is_ok() {
        Some(target.to_string_lossy().into_owned())
    } else {
        let _ = std::fs::remove_file(&tmp);
        None
    }
}

pub fn fetch_picks(limit: usize) -> Result<Vec<StorePick>, String> {
    let url = format!(
        "{}/api/v1/gizlets?kind=app&sort=score&limit={limit}",
        site()
    );
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "12", &url])
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "curl: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let catalog: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let mut picks = parse(&catalog);
    for p in &mut picks {
        if p.cached_icon_path.is_none() {
            p.cached_icon_path = cached_icon_for(&p.id);
        }
    }
    Ok(picks)
}

/// Installs or updates a Store gizlet via `gizlet store install|upgrade` (allowed through
/// `GIZLET_BROKER` without root; Gizlet OS handles on-screen user confirmation), streaming
/// live progress lines back to the UI while running.
pub fn broker_install_or_upgrade_streaming<F>(
    repo: &str,
    installed_id: Option<&str>,
    label: &str,
    on_progress: F,
) -> StoreActionResult
where
    F: Fn(String) + Send + 'static,
{
    let mut cmd = Command::new(gizlet_cli());
    if let Some(id) = installed_id {
        cmd.args(["store", "upgrade", id]);
    } else {
        cmd.args(["store", "install", repo]);
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return StoreActionResult::Failed {
                message: format!("gizlet: {e}"),
            };
        }
    };

    let stderr = child.stderr.take();
    let stdout = child.stdout.take();

    let err_thread = std::thread::spawn(move || {
        let mut last_line = String::new();
        if let Some(err) = stderr {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let t = line.trim();
                if !t.is_empty() {
                    let clean = t.strip_prefix("gizlet: ").unwrap_or(t).to_string();
                    on_progress(clean.clone());
                    last_line = clean;
                }
            }
        }
        last_line
    });

    let mut last_out = String::new();
    if let Some(out) = stdout {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let t = line.trim();
            if !t.is_empty() {
                last_out = t.to_string();
            }
        }
    }

    let status = child.wait();
    let last_err = err_thread.join().unwrap_or_default();

    match status {
        Ok(st) if st.success() => StoreActionResult::Installed {
            label: label.to_string(),
        },
        Ok(st) if st.code() == Some(75) => StoreActionResult::Deferred {
            label: label.to_string(),
        },
        Ok(_) => StoreActionResult::Failed {
            message: if !last_err.is_empty() {
                last_err
            } else if !last_out.is_empty() {
                last_out
            } else {
                "install failed".into()
            },
        },
        Err(e) => StoreActionResult::Failed {
            message: format!("gizlet: {e}"),
        },
    }
}

pub fn sample_picks() -> Vec<StorePick> {
    vec![
        StorePick {
            id: "io.gizlet.overeaten".into(),
            repo: "github.com/gizlet/overeaten".into(),
            name: "Overeaten".into(),
            zh_name: Some("吃吃吃".into()),
            description: "3D sushi buffet action game built in Rust and raylib.".into(),
            zh_description: Some("Rust + raylib 打造的 3D 自助寿司大胃王游戏。".into()),
            category: "game".into(),
            platform: "native".into(),
            color: Some("#c8553d".into()),
            version: "1.4.0".into(),
            icon_url: None,
            cached_icon_path: None,
        },
        StorePick {
            id: "io.gizlet.rustcraft".into(),
            repo: "github.com/gizlet/rustcraft".into(),
            name: "Rustcraft".into(),
            zh_name: Some("方块世界".into()),
            description: "Infinite voxel sandbox with six biomes and crafting.".into(),
            zh_description: Some("无限体素生存沙盒，含六大生物群系与合成系统。".into()),
            category: "game".into(),
            platform: "native".into(),
            color: Some("#4b8b5b".into()),
            version: "0.9.2".into(),
            icon_url: None,
            cached_icon_path: None,
        },
        StorePick {
            id: "io.gizlet.live".into(),
            repo: "github.com/gizlet/live".into(),
            name: "Gizlet Live".into(),
            zh_name: Some("Gizlet 直播电台".into()),
            description: "TV streams and background radio powered by Flutter.".into(),
            zh_description: Some("支持后台播放的掌机电视与电台客户端。".into()),
            category: "app".into(),
            platform: "native".into(),
            color: Some("#7a5ce0".into()),
            version: "0.9.1".into(),
            icon_url: None,
            cached_icon_path: None,
        },
        StorePick {
            id: "io.gizlet.rayui-gallery".into(),
            repo: "github.com/gizlet/rayui-gallery".into(),
            name: "rayui gallery".into(),
            zh_name: Some("rayui 组件库".into()),
            description: "Showcase of every rayui component and design token.".into(),
            zh_description: Some("展示 rayui 全部组件与设计 token 的示例应用。".into()),
            category: "app".into(),
            platform: "native".into(),
            color: Some("#34b6ff".into()),
            version: "0.2.3".into(),
            icon_url: None,
            cached_icon_path: None,
        },
    ]
}

fn parse(catalog: &Value) -> Vec<StorePick> {
    let gizlets = catalog["gizlets"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    gizlets
        .iter()
        .filter_map(|g| {
            let repo = g["repo"].as_str()?.to_string();
            let id = g["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&repo)
                .to_string();
            let name = g["name"].as_str()?.to_string();
            let zh_name = g["names"]["zh-CN"].as_str().map(str::to_string);
            let description = g["description"].as_str().unwrap_or_default().to_string();
            let zh_description = g["descriptions"]["zh-CN"].as_str().map(str::to_string);
            let category = g["category"].as_str().unwrap_or("app").to_string();
            let platform = g["platform"].as_str().unwrap_or("native").to_string();
            let color = g["color"].as_str().map(str::to_string);
            let version = g["version"].as_str().unwrap_or_default().to_string();
            let icon_url = g["device_icon_url"]
                .as_str()
                .filter(|s| s.starts_with("http"))
                .or_else(|| g["icon_url"].as_str().filter(|s| s.starts_with("http")))
                .map(str::to_string);
            Some(StorePick {
                id,
                repo,
                name,
                zh_name,
                description,
                zh_description,
                category,
                platform,
                color,
                version,
                icon_url,
                cached_icon_path: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_store_catalog_entries_with_device_icon_url() {
        let catalog = serde_json::json!({
            "gizlets": [
                {
                    "id": "io.gizlet.overeaten",
                    "repo": "github.com/gizlet/overeaten",
                    "name": "Overeaten",
                    "names": { "zh-CN": "吃吃吃" },
                    "description": "Buffet action",
                    "descriptions": { "zh-CN": "自助餐动作游戏" },
                    "category": "game",
                    "platform": "native",
                    "color": "#c8553d",
                    "version": "1.0.0",
                    "device_icon_url": "https://gizlet.io/assets/overeaten/~device/icon.png",
                    "icon_url": "https://gizlet.io/assets/overeaten/store/icon.png"
                },
                { "repo": "github.com/x/incomplete" }
            ]
        });
        let picks = parse(&catalog);
        assert_eq!(picks.len(), 1);
        assert_eq!(picks[0].id, "io.gizlet.overeaten");
        assert_eq!(picks[0].display_name(Lang::ZhCn), "吃吃吃");
        assert_eq!(picks[0].display_desc(Lang::En), "Buffet action");
        assert_eq!(
            picks[0].icon_url.as_deref(),
            Some("https://gizlet.io/assets/overeaten/~device/icon.png")
        );
    }

    #[test]
    fn validates_png_magic_and_safe_cache_names() {
        assert_eq!(
            safe_cache_filename("io.gizlet.overeaten"),
            "io.gizlet.overeaten.png"
        );
        assert_eq!(safe_cache_filename("../bad/id"), ".._bad_id.png");
    }
}

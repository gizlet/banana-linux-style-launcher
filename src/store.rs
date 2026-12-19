//! Public Gizlet Store catalog client plus broker-backed Store install/upgrade helpers.
//!
//! Resolves the active Store origin via `gizlet network site` (falling back to
//! `GIZLET_MIRROR` or `https://gizlet.io`) and fetches listed apps with `curl`
//! so the launcher carries no TLS stack of its own.

use crate::host::gizlet_cli;
use crate::i18n::Lang;
use serde_json::Value;
use std::process::Command;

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
    Ok(parse(&catalog))
}

/// Installs or updates a Store gizlet via `gizlet store install|upgrade` (allowed through
/// `GIZLET_BROKER` without root; Gizlet OS handles on-screen user confirmation).
pub fn broker_install_or_upgrade(
    repo: &str,
    installed_id: Option<&str>,
    label: &str,
) -> StoreActionResult {
    let mut cmd = Command::new(gizlet_cli());
    if let Some(id) = installed_id {
        cmd.args(["store", "upgrade", id]);
    } else {
        cmd.args(["store", "install", repo]);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => StoreActionResult::Installed {
            label: label.to_string(),
        },
        Ok(out) if out.status.code() == Some(75) => StoreActionResult::Deferred {
            label: label.to_string(),
        },
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr)
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().strip_prefix("gizlet: ").unwrap_or(l.trim()))
                .unwrap_or("install failed")
                .to_string();
            StoreActionResult::Failed { message: err }
        }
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
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_store_catalog_entries() {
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
                    "version": "1.0.0"
                },
                { "repo": "github.com/x/incomplete" }
            ]
        });
        let picks = parse(&catalog);
        assert_eq!(picks.len(), 1);
        assert_eq!(picks[0].id, "io.gizlet.overeaten");
        assert_eq!(picks[0].display_name(Lang::ZhCn), "吃吃吃");
        assert_eq!(picks[0].display_desc(Lang::En), "Buffet action");
    }
}

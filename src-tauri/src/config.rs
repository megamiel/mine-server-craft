use anyhow::{Context, Result, anyhow};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const INVITE_CODE_PREFIX: &str = "MSC1:";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InvitePayload {
    pub n: String,
    pub o: String,
    pub r: String,
    pub t: String,
}

pub fn encode_invite_code(name: &str, owner: &str, repo: &str, token: &str) -> Result<String> {
    let owner = owner.trim();
    let repo = repo.trim();
    let token = token.trim();
    if owner.is_empty() || repo.is_empty() || token.is_empty() {
        return Err(anyhow!(
            "招待コードを作成するには GitHub オーナー名・リポジトリ名・PAT を入力してください"
        ));
    }
    let name = if name.trim().is_empty() {
        repo
    } else {
        name.trim()
    };

    let payload = InvitePayload {
        n: name.to_string(),
        o: owner.to_string(),
        r: repo.to_string(),
        t: token.to_string(),
    };
    let json = serde_json::to_vec(&payload).context("招待コードの生成に失敗しました")?;
    let encoded = URL_SAFE_NO_PAD.encode(json);
    Ok(format!("{}{}", INVITE_CODE_PREFIX, encoded))
}

pub fn decode_invite_code(code: &str) -> Result<InvitePayload> {
    let trimmed = code.trim();
    let Some(rest) = trimmed.strip_prefix(INVITE_CODE_PREFIX) else {
        return Err(anyhow!(
            "招待コードの形式が正しくありません（{} で始まるコードを入力してください）",
            INVITE_CODE_PREFIX
        ));
    };

    let compact: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return Err(anyhow!("招待コードが空です"));
    }

    let bytes = URL_SAFE_NO_PAD
        .decode(compact.as_bytes())
        .map_err(|_| anyhow!("招待コードのデコードに失敗しました（コードが途中で切れていないか確認してください）"))?;

    let mut payload: InvitePayload = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow!("招待コードの内容を読み取れませんでした"))?;

    payload.n = payload.n.trim().to_string();
    payload.o = payload.o.trim().to_string();
    payload.r = payload.r.trim().to_string();
    payload.t = payload.t.trim().to_string();

    if payload.o.is_empty() || payload.r.is_empty() || payload.t.is_empty() {
        return Err(anyhow!("招待コードに必要な情報（オーナー名・リポジトリ名・PAT）が不足しています"));
    }
    if payload.n.is_empty() {
        payload.n = payload.r.clone();
    }

    Ok(payload)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerProfile {
    pub id: String,
    pub name: String,
    pub github_owner: String,
    pub github_repo: String,
    pub github_token: String,
    pub server_dir: String,
    pub java_ram_gb: u32,
    pub max_backups: usize,
    pub split_size_mb: u64,
    #[serde(default)]
    pub installed_base_tag: String,
}

impl ServerProfile {
    pub fn default_with_app_dir(app_data_dir: &Path, id: &str, name: &str) -> Self {
        let default_server_dir = app_data_dir.join("servers").join(id);
        Self {
            id: id.to_string(),
            name: name.to_string(),
            github_owner: String::new(),
            github_repo: String::new(),
            github_token: String::new(),
            server_dir: default_server_dir.to_string_lossy().to_string(),
            java_ram_gb: 4,
            max_backups: 5,
            split_size_mb: 1500,
            installed_base_tag: String::new(),
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.github_owner.trim().is_empty()
            && !self.github_repo.trim().is_empty()
            && !self.github_token.trim().is_empty()
            && !self.server_dir.trim().is_empty()
    }

    fn normalize(&mut self) {
        if self.split_size_mb == 0 {
            self.split_size_mb = 1500;
        }
        if self.max_backups == 0 {
            self.max_backups = 5;
        }
        if self.java_ram_gb == 0 {
            self.java_ram_gb = 4;
        }
        if self.name.trim().is_empty() {
            self.name = if !self.github_repo.trim().is_empty() {
                self.github_repo.clone()
            } else {
                "Minecraft Server".to_string()
            };
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub player_name: String,
    #[serde(default = "default_ram")]
    pub java_ram_gb: u32,
    pub active_profile_id: String,
    pub profiles: Vec<ServerProfile>,
}

/// Legacy single-server config format for automatic migration.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyConfig {
    pub player_name: String,
    pub github_owner: String,
    pub github_repo: String,
    pub github_token: String,
    pub server_dir: String,
    #[serde(default = "default_ram")]
    pub java_ram_gb: u32,
    #[serde(default = "default_backups")]
    pub max_backups: usize,
    #[serde(default = "default_split")]
    pub split_size_mb: u64,
    #[serde(default)]
    pub installed_base_tag: String,
}

fn default_ram() -> u32 {
    4
}
fn default_backups() -> usize {
    5
}
fn default_split() -> u64 {
    1500
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PresetConfig {
    pub name: Option<String>,
    pub github_owner: Option<String>,
    pub github_repo: Option<String>,
    pub github_token: Option<String>,
    pub java_ram_gb: Option<u32>,
    pub max_backups: Option<usize>,
    pub split_size_mb: Option<u64>,
}

impl AppConfig {
    pub fn default_with_app_dir(app_data_dir: &Path) -> Self {
        let first = ServerProfile::default_with_app_dir(app_data_dir, "default", "サーバー 1");
        Self {
            player_name: String::new(),
            java_ram_gb: default_ram(),
            active_profile_id: first.id.clone(),
            profiles: vec![first],
        }
    }

    pub fn active_profile(&self) -> Option<&ServerProfile> {
        self.profiles
            .iter()
            .find(|p| p.id == self.active_profile_id)
            .or_else(|| self.profiles.first())
    }

    pub fn active_profile_mut(&mut self) -> Option<&mut ServerProfile> {
        let target_id = self.active_profile_id.clone();
        if self.profiles.iter().any(|p| p.id == target_id) {
            self.profiles.iter_mut().find(|p| p.id == target_id)
        } else {
            self.profiles.first_mut()
        }
    }

    pub fn is_active_configured(&self) -> bool {
        !self.player_name.trim().is_empty()
            && self
                .active_profile()
                .map(|p| p.is_configured())
                .unwrap_or(false)
    }

    pub fn normalize(&mut self, app_data_dir: &Path) {
        if self.java_ram_gb == 0 {
            self.java_ram_gb = default_ram();
        }
        if self.profiles.is_empty() {
            let first = ServerProfile::default_with_app_dir(app_data_dir, "default", "サーバー 1");
            self.active_profile_id = first.id.clone();
            self.profiles.push(first);
        }
        for p in &mut self.profiles {
            p.normalize();
        }
        if !self.profiles.iter().any(|p| p.id == self.active_profile_id) {
            self.active_profile_id = self.profiles[0].id.clone();
        }
    }
}

pub fn config_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("config.json")
}

pub fn load_config(config_dir: &Path, storage_dir: &Path) -> Result<AppConfig> {
    let path = config_path(config_dir);
    if path.exists() {
        let content = fs::read_to_string(&path).context("Failed to read config.json")?;

        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&content) {
            cfg.normalize(storage_dir);
            return Ok(cfg);
        }

        // Auto-migrate legacy single-server config
        if let Ok(legacy) = serde_json::from_str::<LegacyConfig>(&content) {
            let name = if !legacy.github_repo.trim().is_empty() {
                legacy.github_repo.clone()
            } else {
                "サーバー 1".to_string()
            };
            let mut profile = ServerProfile {
                id: "default".to_string(),
                name,
                github_owner: legacy.github_owner,
                github_repo: legacy.github_repo,
                github_token: legacy.github_token,
                server_dir: legacy.server_dir,
                java_ram_gb: legacy.java_ram_gb,
                max_backups: legacy.max_backups,
                split_size_mb: legacy.split_size_mb,
                installed_base_tag: legacy.installed_base_tag,
            };
            profile.normalize();
            let cfg = AppConfig {
                player_name: legacy.player_name,
                java_ram_gb: legacy.java_ram_gb,
                active_profile_id: profile.id.clone(),
                profiles: vec![profile],
            };
            let _ = save_config(config_dir, &cfg);
            return Ok(cfg);
        }

        return Err(anyhow::anyhow!("config.json の形式を解析できませんでした"));
    }

    let mut cfg = AppConfig::default_with_app_dir(storage_dir);

    // Optional preset.json next to executable for streamlined distribution
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let preset_path = exe_dir.join("preset.json");
            if preset_path.exists() {
                if let Ok(raw) = fs::read_to_string(&preset_path) {
                    if let Ok(preset) = serde_json::from_str::<PresetConfig>(&raw) {
                        if let Some(p) = cfg.profiles.first_mut() {
                            if let Some(v) = preset.name {
                                p.name = v;
                            }
                            if let Some(v) = preset.github_owner {
                                p.github_owner = v;
                            }
                            if let Some(v) = preset.github_repo {
                                p.github_repo = v;
                            }
                            if let Some(v) = preset.github_token {
                                p.github_token = v;
                            }
                            if let Some(v) = preset.java_ram_gb {
                                p.java_ram_gb = v;
                            }
                            if let Some(v) = preset.max_backups {
                                p.max_backups = v;
                            }
                            if let Some(v) = preset.split_size_mb {
                                p.split_size_mb = v;
                            }
                        }
                    }
                }
            }
        }
    }

    cfg.normalize(storage_dir);
    Ok(cfg)
}

pub fn save_config(app_data_dir: &Path, cfg: &AppConfig) -> Result<()> {
    fs::create_dir_all(app_data_dir).context("Failed to create app data dir")?;
    let path = config_path(app_data_dir);
    let content = serde_json::to_string_pretty(cfg).context("Failed to serialize config")?;
    fs::write(&path, content).context("Failed to write config.json")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_code_round_trip() {
        let code = encode_invite_code(
            "アレックスのMod鯖",
            "megamiel",
            "mc-alexs",
            "github_pat_12345_ABC",
        )
        .unwrap();
        assert!(code.starts_with(INVITE_CODE_PREFIX));
        assert!(!code.contains('='));
        assert!(!code.contains('+'));
        assert!(!code.contains('/'));

        let decoded = decode_invite_code(&code).unwrap();
        assert_eq!(
            decoded,
            InvitePayload {
                n: "アレックスのMod鯖".to_string(),
                o: "megamiel".to_string(),
                r: "mc-alexs".to_string(),
                t: "github_pat_12345_ABC".to_string(),
            }
        );
    }

    #[test]
    fn invite_code_ignores_surrounding_and_wrapped_whitespace() {
        let code = encode_invite_code("Test", "owner", "repo", "pat_xyz").unwrap();
        let mid = code.len() / 2;
        let wrapped = format!("  {}\n{}  ", &code[..mid], &code[mid..]);
        let decoded = decode_invite_code(&wrapped).unwrap();
        assert_eq!(decoded.o, "owner");
        assert_eq!(decoded.r, "repo");
        assert_eq!(decoded.t, "pat_xyz");
    }

    #[test]
    fn invite_code_rejects_invalid_inputs() {
        assert!(encode_invite_code("Name", "", "repo", "pat").is_err());
        assert!(decode_invite_code("INVALID:abc").is_err());
        assert!(decode_invite_code("MSC1:not-valid-json").is_err());
    }
}

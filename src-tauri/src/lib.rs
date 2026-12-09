mod archive;
mod config;
mod discord;
mod github;
mod java;
mod network;
mod server;

use anyhow::Result;
use chrono::Utc;
use config::{AppConfig, ServerProfile};
use github::{BASE_TAG_PREFIX, GitHubClient, ServerStatus, WORLD_TAG_PREFIX};
use serde::Serialize;
use server::ServerHandle;
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tokio::sync::{Mutex, watch};

const MAX_LOG_LINES: usize = 500;
const HEARTBEAT_INTERVAL_SECS: u64 = 300; // 5 minutes
const FIXED_MAX_BACKUPS: usize = 5;
const FIXED_SPLIT_SIZE_MB: u64 = 1500;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub phase: String,
    pub percent: f64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatusSnapshot {
    pub status: ServerStatus,
    pub is_stale: bool,
    pub minutes_since_update: i64,
    pub has_base_release: bool,
    pub has_world_release: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSnapshot {
    pub phase: String, // "idle" | "starting" | "running" | "stopping" | "uploading"
    pub active_address: String,
    pub logs: Vec<String>,
}

pub struct AppState {
    pub phase: Mutex<String>,
    pub active_address: Mutex<String>,
    pub server_handle: Mutex<Option<ServerHandle>>,
    pub heartbeat_stop: Mutex<Option<watch::Sender<bool>>>,
    pub current_status_sha: Mutex<Option<String>>,
    pub base_fingerprint_at_start: Mutex<Option<String>>,
    pub logs: Arc<Mutex<VecDeque<String>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            phase: Mutex::new("idle".to_string()),
            active_address: Mutex::new(String::new()),
            server_handle: Mutex::new(None),
            heartbeat_stop: Mutex::new(None),
            current_status_sha: Mutex::new(None),
            base_fingerprint_at_start: Mutex::new(None),
            logs: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES))),
        }
    }
}

fn app_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|e| format!("アプリデータフォルダの取得に失敗しました: {}", e))
}

fn is_dir_writable(dir: &std::path::Path) -> bool {
    let probe = dir.join(".msc_write_probe");
    if fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&probe)
        .is_ok()
    {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}

/// Directory for heavy data (`servers/`, `runtime/`, `tmp_sync/`).
/// Uses the install directory (next to the executable) in release builds when writable,
/// falling back to `app_local_data_dir` in debug builds or protected folders.
fn storage_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    if !cfg!(debug_assertions) {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                if is_dir_writable(exe_dir) {
                    return Ok(exe_dir.to_path_buf());
                }
            }
        }
    }
    app_data_dir(app)
}

fn emit_progress(app: &AppHandle, phase: &str, percent: f64, message: impl Into<String>) {
    let _ = app.emit(
        "sync-progress",
        ProgressEvent {
            phase: phase.to_string(),
            percent: percent.clamp(0.0, 100.0),
            message: message.into(),
        },
    );
}

#[tauri::command]
fn get_config(app: AppHandle) -> Result<AppConfig, String> {
    let cfg_dir = app_data_dir(&app)?;
    let storage_dir = storage_data_dir(&app)?;
    config::load_config(&cfg_dir, &storage_dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_config(app: AppHandle, mut cfg: AppConfig) -> Result<AppConfig, String> {
    let cfg_dir = app_data_dir(&app)?;
    let storage_dir = storage_data_dir(&app)?;
    cfg.normalize(&storage_dir);
    config::save_config(&cfg_dir, &cfg).map_err(|e| e.to_string())?;
    Ok(cfg)
}

#[tauri::command]
fn new_profile_template(app: AppHandle, index: usize) -> Result<ServerProfile, String> {
    let storage_dir = storage_data_dir(&app)?;
    let id = format!("srv-{}", Utc::now().timestamp_millis());
    let name = format!("サーバー {}", index);
    Ok(ServerProfile::default_with_app_dir(&storage_dir, &id, &name))
}

#[tauri::command]
fn export_invite_code(
    name: String,
    owner: String,
    repo: String,
    token: String,
) -> Result<String, String> {
    config::encode_invite_code(&name, &owner, &repo, &token).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_invite_code(
    app: AppHandle,
    code: String,
    player_name: Option<String>,
) -> Result<AppConfig, String> {
    let payload = config::decode_invite_code(&code).map_err(|e| e.to_string())?;
    let cfg_dir = app_data_dir(&app)?;
    let storage_dir = storage_data_dir(&app)?;
    let mut cfg = config::load_config(&cfg_dir, &storage_dir).map_err(|e| e.to_string())?;

    if let Some(pn) = player_name {
        let trimmed = pn.trim();
        if !trimmed.is_empty() {
            cfg.player_name = trimmed.to_string();
        }
    }

    if cfg.profiles.len() == 1 && !cfg.profiles[0].is_configured() {
        let p = &mut cfg.profiles[0];
        p.name = payload.n;
        p.github_owner = payload.o;
        p.github_repo = payload.r;
        p.github_token = payload.t;
        cfg.active_profile_id = p.id.clone();
    } else {
        let id = format!("srv-{}", Utc::now().timestamp_millis());
        let mut created = ServerProfile::default_with_app_dir(&storage_dir, &id, &payload.n);
        created.github_owner = payload.o;
        created.github_repo = payload.r;
        created.github_token = payload.t;
        cfg.active_profile_id = created.id.clone();
        cfg.profiles.push(created);
    }

    cfg.normalize(&storage_dir);
    config::save_config(&cfg_dir, &cfg).map_err(|e| e.to_string())?;
    Ok(cfg)
}

#[tauri::command]
fn detect_hamachi() -> Option<String> {
    network::detect_hamachi_ip()
}

#[tauri::command]
fn open_server_folder(app: AppHandle) -> Result<(), String> {
    let cfg_dir = app_data_dir(&app)?;
    let storage_dir = storage_data_dir(&app)?;
    let cfg = config::load_config(&cfg_dir, &storage_dir).map_err(|e| e.to_string())?;
    let profile = cfg
        .active_profile()
        .ok_or_else(|| "サーバープロファイルが見つかりません".to_string())?;
    let server_dir = PathBuf::from(&profile.server_dir);
    fs::create_dir_all(&server_dir).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(&server_dir)
            .spawn()
            .map_err(|e| format!("フォルダを開けませんでした: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
async fn get_runtime_snapshot(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    let phase = state.phase.lock().await.clone();
    let active_address = state.active_address.lock().await.clone();
    let logs = state.logs.lock().await.iter().cloned().collect();
    Ok(RuntimeSnapshot {
        phase,
        active_address,
        logs,
    })
}

#[tauri::command]
async fn test_github_connection(
    owner: String,
    repo: String,
    token: String,
) -> Result<String, String> {
    let gh = GitHubClient::new(&owner, &repo, &token).map_err(|e| e.to_string())?;
    let branch = gh.test_connection().await.map_err(|e| e.to_string())?;
    Ok(format!("接続成功 (デフォルトブランチ: {})", branch))
}

#[tauri::command]
async fn test_discord_webhook(
    webhook_url: String,
    server_name: String,
) -> Result<String, String> {
    discord::send_test(&webhook_url, &server_name)
        .await
        .map_err(|e| e.to_string())?;
    Ok("テスト通知を送信しました".to_string())
}

#[tauri::command]
async fn save_discord_webhook(app: AppHandle, webhook_url: String) -> Result<(), String> {
    let validated = discord::validate_webhook_url(&webhook_url).map_err(|e| e.to_string())?;
    let cfg_dir = app_data_dir(&app)?;
    let storage_dir = storage_data_dir(&app)?;
    let cfg = config::load_config(&cfg_dir, &storage_dir).map_err(|e| e.to_string())?;
    let profile = cfg
        .active_profile()
        .ok_or_else(|| "サーバープロファイルが見つかりません".to_string())?;
    if !profile.is_configured() {
        return Err("先に GitHub 設定を完了してください".to_string());
    }

    let gh = GitHubClient::new(
        &profile.github_owner,
        &profile.github_repo,
        &profile.github_token,
    )
    .map_err(|e| e.to_string())?;

    let (mut status, sha) = gh.get_status().await.map_err(|e| e.to_string())?;
    if status.discord_webhook_url == validated {
        return Ok(());
    }
    status.discord_webhook_url = validated;

    gh.update_status(
        &status,
        sha.as_deref(),
        "chore: update discord webhook",
    )
    .await
    .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
async fn fetch_remote_status(app: AppHandle) -> Result<RemoteStatusSnapshot, String> {
    let cfg_dir = app_data_dir(&app)?;
    let storage_dir = storage_data_dir(&app)?;
    let cfg = config::load_config(&cfg_dir, &storage_dir).map_err(|e| e.to_string())?;
    if !cfg.is_active_configured() {
        return Err("このサーバーの設定が完了していません".to_string());
    }
    let profile = cfg
        .active_profile()
        .ok_or_else(|| "サーバープロファイルが見つかりません".to_string())?;

    let gh = GitHubClient::new(
        &profile.github_owner,
        &profile.github_repo,
        &profile.github_token,
    )
    .map_err(|e| e.to_string())?;

    let (status, _sha) = gh.get_status().await.map_err(|e| e.to_string())?;
    let releases = gh.list_releases().await.unwrap_or_default();
    let has_base_release = releases
        .iter()
        .any(|r| r.tag_name.starts_with(BASE_TAG_PREFIX) && !r.assets.is_empty());
    let has_world_release = releases
        .iter()
        .any(|r| r.tag_name.starts_with(WORLD_TAG_PREFIX) && !r.assets.is_empty());

    let minutes_since_update = chrono::DateTime::parse_from_rfc3339(&status.updated_at)
        .map(|dt| (Utc::now() - dt.with_timezone(&Utc)).num_minutes())
        .unwrap_or(0);

    // Heartbeat is every 5 minutes; consider stale if >= 12 minutes without update
    let is_stale = status.status == "online" && minutes_since_update >= 12;

    Ok(RemoteStatusSnapshot {
        status,
        is_stale,
        minutes_since_update,
        has_base_release,
        has_world_release,
    })
}

#[tauri::command]
async fn force_unlock(app: AppHandle) -> Result<(), String> {
    let cfg_dir = app_data_dir(&app)?;
    let storage_dir = storage_data_dir(&app)?;
    let cfg = config::load_config(&cfg_dir, &storage_dir).map_err(|e| e.to_string())?;
    let profile = cfg
        .active_profile()
        .ok_or_else(|| "サーバープロファイルが見つかりません".to_string())?;

    let gh = GitHubClient::new(
        &profile.github_owner,
        &profile.github_repo,
        &profile.github_token,
    )
    .map_err(|e| e.to_string())?;

    let (mut status, sha) = gh.get_status().await.map_err(|e| e.to_string())?;
    status.status = "offline".to_string();
    status.host = String::new();
    status.address = String::new();
    status.updated_at = Utc::now().to_rfc3339();

    gh.update_status(
        &status,
        sha.as_deref(),
        &format!("chore: force unlock by {}", cfg.player_name),
    )
    .await
    .map_err(|e| e.to_string())?;

    if !status.discord_webhook_url.trim().is_empty() {
        let _ = discord::notify_unlocked(
            &status.discord_webhook_url,
            &profile.name,
            &cfg.player_name,
        )
        .await;
    }

    Ok(())
}

#[tauri::command]
async fn start_server(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    {
        let mut phase = state.phase.lock().await;
        if *phase != "idle" {
            return Err("すでに別の処理が実行中です".to_string());
        }
        *phase = "starting".to_string();
    }

    let result = start_server_inner(&app, &state).await;
    if result.is_err() {
        *state.phase.lock().await = "idle".to_string();
        *state.active_address.lock().await = String::new();
    }
    result.map_err(|e| e.to_string())
}

async fn start_server_inner(app: &AppHandle, state: &State<'_, AppState>) -> Result<String> {
    let cfg_dir = app_data_dir(app).map_err(|e| anyhow::anyhow!(e))?;
    let storage_dir = storage_data_dir(app).map_err(|e| anyhow::anyhow!(e))?;
    let mut cfg = config::load_config(&cfg_dir, &storage_dir)?;
    if !cfg.is_active_configured() {
        return Err(anyhow::anyhow!("このサーバーの設定を先に完了してください"));
    }
    let profile = cfg
        .active_profile()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("サーバープロファイルが見つかりません"))?;

    let hamachi_ip = network::detect_hamachi_ip().ok_or_else(|| {
        anyhow::anyhow!(
            "Hamachi の IP (25.x.x.x) が見つかりません。Hamachi を起動してネットワークに接続してから再試行してください。"
        )
    })?;

    let gh = GitHubClient::new(
        &profile.github_owner,
        &profile.github_repo,
        &profile.github_token,
    )?;

    emit_progress(app, "starting", 5.0, "現在のサーバー状態を確認中...");
    let (remote_status, sha) = gh.get_status().await?;
    if remote_status.status == "online" {
        return Err(anyhow::anyhow!(
            "すでに {} さんがサーバーを起動中です ({})",
            remote_status.host,
            remote_status.address
        ));
    }

    let server_dir = PathBuf::from(&profile.server_dir);
    fs::create_dir_all(&server_dir)?;
    let port = network::read_server_port(&server_dir);
    let address = format!("{}:{}", hamachi_ip, port);

    // Acquire optimistic lock
    emit_progress(app, "starting", 10.0, "起動ロックを取得中...");
    let mut new_status = remote_status.clone();
    new_status.status = "online".to_string();
    new_status.host = cfg.player_name.clone();
    new_status.address = address.clone();
    new_status.updated_at = Utc::now().to_rfc3339();

    let locked_sha = gh
        .update_status(
            &new_status,
            sha.as_deref(),
            &format!("chore: start server by {}", cfg.player_name),
        )
        .await?;
    *state.current_status_sha.lock().await = Some(locked_sha.clone());

    let setup_res: Result<PathBuf> = async {
        // 1. Ensure Java 17
        let app_clone = app.clone();
        let java_exe = java::ensure_java17(&storage_dir, move |pct, msg| {
            emit_progress(&app_clone, "starting", 10.0 + pct * 0.2, msg);
        })
        .await?;

        let tmp_dir = server::temp_sync_dir(&storage_dir);
        if tmp_dir.exists() {
            let _ = fs::remove_dir_all(&tmp_dir);
        }
        fs::create_dir_all(&tmp_dir)?;

        // 2. Sync server base (Forge libraries, mods, config) if needed
        if let Some(base_rel) = gh.find_latest_release_by_prefix(BASE_TAG_PREFIX).await? {
            let has_libs = server_dir.join("libraries").exists();
            if profile.installed_base_tag != base_rel.tag_name || !has_libs {
                emit_progress(app, "starting", 32.0, "サーバー本体・Mod をダウンロード中...");
                let base_dl_dir = tmp_dir.join("base_dl");
                let app_dl = app.clone();
                let parts = gh
                    .download_release_assets(&base_rel, &base_dl_dir, move |pct, msg| {
                        emit_progress(&app_dl, "starting", 32.0 + pct * 0.23, msg);
                    })
                    .await?;

                let server_dir_clone = server_dir.clone();
                let mods_dir = server_dir.join("mods");
                if mods_dir.exists() {
                    let _ = fs::remove_dir_all(&mods_dir);
                }
                let work_dir = tmp_dir.join("base_work");
                fs::create_dir_all(&work_dir)?;
                let app_ex = app.clone();
                tokio::task::spawn_blocking(move || {
                    archive::join_and_extract(
                        parts,
                        &work_dir,
                        &server_dir_clone,
                        move |pct, msg| {
                            emit_progress(&app_ex, "starting", 55.0 + pct * 0.1, msg);
                        },
                    )
                })
                .await??;

                if let Some(p_mut) = cfg.active_profile_mut() {
                    p_mut.installed_base_tag = base_rel.tag_name.clone();
                }
                let _ = config::save_config(&cfg_dir, &cfg);
            }
        }

        // 3. Sync latest world release
        if let Some(world_rel) = gh.find_latest_release_by_prefix(WORLD_TAG_PREFIX).await? {
            emit_progress(app, "starting", 65.0, "最新ワールドをダウンロード中...");
            let world_dl_dir = tmp_dir.join("world_dl");
            let app_dl = app.clone();
            let parts = gh
                .download_release_assets(&world_rel, &world_dl_dir, move |pct, msg| {
                    emit_progress(&app_dl, "starting", 65.0 + pct * 0.22, msg);
                })
                .await?;

            // Keep 1 local backup before replacing world
            let world_dir = server_dir.join("world");
            let prev_dir = server_dir.join("world_prev_local");
            if world_dir.exists() {
                if prev_dir.exists() {
                    let _ = fs::remove_dir_all(&prev_dir);
                }
                let _ = fs::rename(&world_dir, &prev_dir);
            }
            fs::create_dir_all(&world_dir)?;

            let work_dir = tmp_dir.join("world_work");
            fs::create_dir_all(&work_dir)?;
            let app_ex = app.clone();
            let world_dir_clone = world_dir.clone();
            tokio::task::spawn_blocking(move || {
                archive::join_and_extract(parts, &work_dir, &world_dir_clone, move |pct, msg| {
                    emit_progress(&app_ex, "starting", 87.0 + pct * 0.1, msg);
                })
            })
            .await??;
        } else if !server_dir.join("world").exists() {
            return Err(anyhow::anyhow!(
                "GitHub Releases にワールドデータがまだ登録されていません。先に設定画面から「初回アップロード」を実行してください。"
            ));
        }

        let _ = fs::remove_dir_all(&tmp_dir);
        server::ensure_eula_accepted(&server_dir)?;
        Ok(java_exe)
    }
    .await;

    let java_exe = match setup_res {
        Ok(j) => j,
        Err(e) => {
            let mut revert = new_status.clone();
            revert.status = "offline".to_string();
            revert.host = String::new();
            revert.address = String::new();
            revert.updated_at = Utc::now().to_rfc3339();
            let sha_now = state.current_status_sha.lock().await.clone();
            let _ = gh
                .update_status(&revert, sha_now.as_deref(), "chore: rollback failed start")
                .await;
            return Err(e);
        }
    };

    emit_progress(app, "starting", 98.0, "Minecraft サーバーを起動中...");

    let server_dir_fp = server_dir.clone();
    if let Ok(fp) =
        tokio::task::spawn_blocking(move || archive::compute_base_fingerprint(&server_dir_fp)).await
    {
        *state.base_fingerprint_at_start.lock().await = Some(fp);
    }

    state.logs.lock().await.clear();

    let (log_tx, mut log_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let handle =
        server::spawn_minecraft_server(&java_exe, &server_dir, cfg.java_ram_gb, log_tx)?;
    *state.server_handle.lock().await = Some(handle);
    *state.phase.lock().await = "running".to_string();
    *state.active_address.lock().await = address.clone();

    let logs_arc = state.logs.clone();
    let app_log = app.clone();
    let webhook_for_start = new_status.discord_webhook_url.clone();
    let server_name_for_start = profile.name.clone();
    let host_for_start = cfg.player_name.clone();
    let address_for_start = address.clone();
    tokio::spawn(async move {
        let mut notified_ready = false;
        while let Some(line) = log_rx.recv().await {
            if !notified_ready
                && !webhook_for_start.trim().is_empty()
                && discord::is_server_ready_log(&line)
            {
                notified_ready = true;
                let url = webhook_for_start.clone();
                let sname = server_name_for_start.clone();
                let host = host_for_start.clone();
                let addr = address_for_start.clone();
                tokio::spawn(async move {
                    let _ = discord::notify_started(&url, &sname, &host, &addr).await;
                });
            }
            {
                let mut buf = logs_arc.lock().await;
                if buf.len() >= MAX_LOG_LINES {
                    buf.pop_front();
                }
                buf.push_back(line.clone());
            }
            let _ = app_log.emit("server-log", line);
        }
    });

    // Spawn periodic heartbeat task
    let (hb_tx, mut hb_rx) = watch::channel(false);
    *state.heartbeat_stop.lock().await = Some(hb_tx);

    let gh_hb = gh.clone();
    let player_hb = cfg.player_name.clone();
    let addr_hb = address.clone();
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(std::time::Duration::from_secs(HEARTBEAT_INTERVAL_SECS));
        interval.tick().await;
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    if let Ok((mut st, sha_cur)) = gh_hb.get_status().await {
                        if st.status == "online" && st.host == player_hb {
                            st.address = addr_hb.clone();
                            st.updated_at = Utc::now().to_rfc3339();
                            let _ = gh_hb.update_status(&st, sha_cur.as_deref(), "chore: heartbeat").await;
                        }
                    }
                }
                _ = hb_rx.changed() => {
                    if *hb_rx.borrow() {
                        break;
                    }
                }
            }
        }
    });

    emit_progress(app, "running", 100.0, "サーバーが稼働中です");
    Ok(address)
}

#[tauri::command]
async fn send_server_command(state: State<'_, AppState>, command: String) -> Result<(), String> {
    let mut guard = state.server_handle.lock().await;
    let Some(handle) = guard.as_mut() else {
        return Err("サーバーは起動していません".to_string());
    };
    server::send_server_command(handle, &command)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn stop_and_save_server(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut phase = state.phase.lock().await;
        if *phase != "running" {
            return Err("停止できるサーバーが稼働していません".to_string());
        }
        *phase = "stopping".to_string();
    }

    if let Some(tx) = state.heartbeat_stop.lock().await.take() {
        let _ = tx.send(true);
    }

    let result = stop_and_save_inner(&app, &state).await;
    *state.phase.lock().await = "idle".to_string();
    *state.active_address.lock().await = String::new();
    result.map_err(|e| e.to_string())
}

async fn stop_and_save_inner(app: &AppHandle, state: &State<'_, AppState>) -> Result<()> {
    let cfg_dir = app_data_dir(app).map_err(|e| anyhow::anyhow!(e))?;
    let storage_dir = storage_data_dir(app).map_err(|e| anyhow::anyhow!(e))?;
    let mut cfg = config::load_config(&cfg_dir, &storage_dir)?;
    let profile = cfg
        .active_profile()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("サーバープロファイルが見つかりません"))?;

    let gh = GitHubClient::new(
        &profile.github_owner,
        &profile.github_repo,
        &profile.github_token,
    )?;

    emit_progress(app, "stopping", 5.0, "サーバーへ stop コマンドを送信中...");
    if let Some(handle) = state.server_handle.lock().await.take() {
        server::graceful_stop(handle).await?;
    }

    *state.phase.lock().await = "uploading".to_string();

    let server_dir = PathBuf::from(&profile.server_dir);
    let world_dir = server_dir.join("world");
    let tmp_dir = server::temp_sync_dir(&storage_dir);
    if tmp_dir.exists() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }
    fs::create_dir_all(&tmp_dir)?;

    let split_bytes = FIXED_SPLIT_SIZE_MB * 1024 * 1024;
    let now_jst = Utc::now() + chrono::Duration::hours(9);
    let stamp = now_jst.format("%Y%m%d-%H%M%S").to_string();

    // Detect if server base (mods, config, libraries, properties) changed during the session
    let prev_fp = state.base_fingerprint_at_start.lock().await.take();
    let server_dir_fp = server_dir.clone();
    let curr_fp =
        tokio::task::spawn_blocking(move || archive::compute_base_fingerprint(&server_dir_fp))
            .await?;
    let base_changed = prev_fp.as_deref().map(|p| p != curr_fp).unwrap_or(false);

    let mut new_base_tag: Option<String> = None;
    if base_changed {
        emit_progress(app, "uploading", 12.0, "変更された Mod・設定を圧縮中...");
        let src_clone = server_dir.clone();
        let out_dir = tmp_dir.join("base_out");
        let app_bp = app.clone();
        let base_parts = tokio::task::spawn_blocking(move || {
            archive::pack_and_split(
                &src_clone,
                &out_dir,
                "server-base",
                split_bytes,
                true,
                move |pct, msg| {
                    emit_progress(&app_bp, "uploading", 12.0 + pct * 0.13, msg);
                },
            )
        })
        .await??;

        let base_tag = format!("{}{}", BASE_TAG_PREFIX, stamp);
        let app_bu = app.clone();
        gh.create_release_and_upload(
            &base_tag,
            &format!(
                "Server Base {} ({})",
                now_jst.format("%Y/%m/%d %H:%M"),
                cfg.player_name
            ),
            &format!("Updated by {} at {}", cfg.player_name, now_jst.to_rfc3339()),
            &base_parts,
            move |pct, msg| {
                emit_progress(&app_bu, "uploading", 25.0 + pct * 0.15, msg);
            },
        )
        .await?;

        let _ = gh.cleanup_old_base_releases(3).await;
        if let Some(p_mut) = cfg.active_profile_mut() {
            p_mut.installed_base_tag = base_tag.clone();
        }
        let _ = config::save_config(&cfg_dir, &cfg);
        new_base_tag = Some(base_tag);
    }

    let world_start_pct = if base_changed { 40.0 } else { 15.0 };
    let world_pack_span = if base_changed { 20.0 } else { 35.0 };
    let world_ul_start = world_start_pct + world_pack_span;
    let world_ul_span = 90.0 - world_ul_start;

    emit_progress(app, "uploading", world_start_pct, "ワールドデータを圧縮・分割中...");

    let out_dir = tmp_dir.join("world_out");
    let app_pack = app.clone();
    let parts = tokio::task::spawn_blocking(move || {
        archive::pack_and_split(
            &world_dir,
            &out_dir,
            "world",
            split_bytes,
            false,
            move |pct, msg| {
                emit_progress(
                    &app_pack,
                    "uploading",
                    world_start_pct + pct * (world_pack_span / 100.0),
                    msg,
                );
            },
        )
    })
    .await??;

    let tag_name = format!("{}{}", WORLD_TAG_PREFIX, stamp);
    let title = format!(
        "World Save {} ({})",
        now_jst.format("%Y/%m/%d %H:%M"),
        cfg.player_name
    );

    let app_ul = app.clone();
    gh.create_release_and_upload(
        &tag_name,
        &title,
        &format!("Saved by {} at {}", cfg.player_name, now_jst.to_rfc3339()),
        &parts,
        move |pct, msg| {
            emit_progress(
                &app_ul,
                "uploading",
                world_ul_start + pct * (world_ul_span / 100.0),
                msg,
            );
        },
    )
    .await?;

    let _ = fs::remove_dir_all(&tmp_dir);

    emit_progress(app, "uploading", 92.0, "古いバックアップを整理中...");
    let _ = gh.cleanup_old_world_releases(FIXED_MAX_BACKUPS).await;

    emit_progress(app, "uploading", 96.0, "ステータスをオフラインへ更新中...");
    let (mut remote_status, sha_now) = gh.get_status().await?;
    remote_status.status = "offline".to_string();
    remote_status.host = String::new();
    remote_status.address = String::new();
    remote_status.updated_at = Utc::now().to_rfc3339();
    remote_status.last_saved_by = cfg.player_name.clone();
    remote_status.last_saved_at = Utc::now().to_rfc3339();
    remote_status.latest_world_tag = tag_name;
    if let Some(bt) = new_base_tag {
        remote_status.latest_base_tag = bt;
    }

    gh.update_status(
        &remote_status,
        sha_now.as_deref(),
        &format!("chore: stop and save by {}", cfg.player_name),
    )
    .await?;

    if !remote_status.discord_webhook_url.trim().is_empty() {
        let _ = discord::notify_stopped(&remote_status.discord_webhook_url, &profile.name).await;
    }

    emit_progress(app, "idle", 100.0, "保存と停止が完了しました");
    Ok(())
}

/// Admin helper: upload existing local server folder (base + world) to GitHub Releases.
#[tauri::command]
async fn upload_initial_server(
    app: AppHandle,
    state: State<'_, AppState>,
    source_dir: String,
    upload_base: bool,
    upload_world: bool,
) -> Result<String, String> {
    {
        let mut phase = state.phase.lock().await;
        if *phase != "idle" {
            return Err("他の処理が実行中です".to_string());
        }
        *phase = "uploading".to_string();
    }

    let res = upload_initial_inner(&app, &source_dir, upload_base, upload_world).await;
    *state.phase.lock().await = "idle".to_string();
    res.map_err(|e| e.to_string())
}

async fn upload_initial_inner(
    app: &AppHandle,
    source_dir: &str,
    upload_base: bool,
    upload_world: bool,
) -> Result<String> {
    let cfg_dir = app_data_dir(app).map_err(|e| anyhow::anyhow!(e))?;
    let storage_dir = storage_data_dir(app).map_err(|e| anyhow::anyhow!(e))?;
    let mut cfg = config::load_config(&cfg_dir, &storage_dir)?;
    if !cfg.is_active_configured() {
        return Err(anyhow::anyhow!("先に基本設定を保存してください"));
    }
    let profile = cfg
        .active_profile()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("サーバープロファイルが見つかりません"))?;

    let src = PathBuf::from(source_dir);
    if !src.exists() {
        return Err(anyhow::anyhow!(
            "指定されたフォルダが存在しません: {}",
            source_dir
        ));
    }

    let gh = GitHubClient::new(
        &profile.github_owner,
        &profile.github_repo,
        &profile.github_token,
    )?;
    gh.ensure_state_branch().await?;

    let tmp_dir = server::temp_sync_dir(&storage_dir);
    if tmp_dir.exists() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }
    fs::create_dir_all(&tmp_dir)?;

    let split_bytes = FIXED_SPLIT_SIZE_MB * 1024 * 1024;
    let now_jst = Utc::now() + chrono::Duration::hours(9);
    let stamp = now_jst.format("%Y%m%d-%H%M%S").to_string();

    let (mut status, sha) = gh.get_status().await?;

    if upload_base {
        emit_progress(app, "uploading", 5.0, "サーバー本体・Mod を圧縮中...");
        let src_clone = src.clone();
        let out_dir = tmp_dir.join("init_base");
        let app_p = app.clone();
        let parts = tokio::task::spawn_blocking(move || {
            archive::pack_and_split(
                &src_clone,
                &out_dir,
                "server-base",
                split_bytes,
                true,
                move |pct, msg| {
                    emit_progress(&app_p, "uploading", 5.0 + pct * 0.25, msg);
                },
            )
        })
        .await??;

        let tag = format!("{}{}", BASE_TAG_PREFIX, stamp);
        let app_u = app.clone();
        gh.create_release_and_upload(
            &tag,
            &format!("Server Base {}", now_jst.format("%Y/%m/%d %H:%M")),
            "Server libraries, mods, and configs",
            &parts,
            move |pct, msg| {
                emit_progress(&app_u, "uploading", 30.0 + pct * 0.2, msg);
            },
        )
        .await?;

        status.latest_base_tag = tag.clone();
        if let Some(p_mut) = cfg.active_profile_mut() {
            p_mut.installed_base_tag = tag;
        }
        let _ = config::save_config(&cfg_dir, &cfg);
    }

    if upload_world {
        let world_dir = src.join("world");
        if !world_dir.exists() {
            return Err(anyhow::anyhow!(
                "world フォルダが見つかりません: {}",
                world_dir.display()
            ));
        }

        emit_progress(app, "uploading", 52.0, "ワールドデータを圧縮中...");
        let out_dir = tmp_dir.join("init_world");
        let app_p = app.clone();
        let parts = tokio::task::spawn_blocking(move || {
            archive::pack_and_split(
                &world_dir,
                &out_dir,
                "world",
                split_bytes,
                false,
                move |pct, msg| {
                    emit_progress(&app_p, "uploading", 52.0 + pct * 0.23, msg);
                },
            )
        })
        .await??;

        let tag = format!("{}{}", WORLD_TAG_PREFIX, stamp);
        let app_u = app.clone();
        gh.create_release_and_upload(
            &tag,
            &format!("Initial World {}", now_jst.format("%Y/%m/%d %H:%M")),
            &format!("Initial upload by {}", cfg.player_name),
            &parts,
            move |pct, msg| {
                emit_progress(&app_u, "uploading", 75.0 + pct * 0.2, msg);
            },
        )
        .await?;

        status.latest_world_tag = tag;
        status.last_saved_by = cfg.player_name.clone();
        status.last_saved_at = Utc::now().to_rfc3339();
    }

    let _ = fs::remove_dir_all(&tmp_dir);

    status.updated_at = Utc::now().to_rfc3339();
    gh.update_status(
        &status,
        sha.as_deref(),
        &format!("chore: initial upload by {}", cfg.player_name),
    )
    .await?;

    emit_progress(app, "idle", 100.0, "初回アップロードが完了しました");
    Ok("アップロードが完了しました".to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(AppState::default())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle().clone();
                let state = app.state::<AppState>();
                let current_phase = match state.phase.try_lock() {
                    Ok(guard) => guard.clone(),
                    Err(_) => "busy".to_string(),
                };
                if current_phase != "idle" {
                    api.prevent_close();
                    let _ = app.emit("close-requested", current_phase);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            new_profile_template,
            export_invite_code,
            import_invite_code,
            detect_hamachi,
            open_server_folder,
            get_runtime_snapshot,
            test_github_connection,
            test_discord_webhook,
            save_discord_webhook,
            fetch_remote_status,
            force_unlock,
            start_server,
            send_server_command,
            stop_and_save_server,
            upload_initial_server,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

use anyhow::{Context, Result, anyhow};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use walkdir::WalkDir;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub struct ServerHandle {
    pub child: Child,
    pub stdin: ChildStdin,
}

/// Detect Forge win_args.txt or fallback jar inside `server_dir`.
pub fn detect_launch_args(server_dir: &Path, ram_gb: u32) -> Result<Vec<String>> {
    let mut args = vec![
        format!("-Xmx{}G", ram_gb.max(2)),
        format!("-Xms{}G", (ram_gb / 2).max(1)),
    ];

    // Check Forge / NeoForge win_args.txt inside libraries/
    let libs_dir = server_dir.join("libraries");
    if libs_dir.exists() {
        for entry in WalkDir::new(&libs_dir).into_iter().flatten() {
            if entry.file_type().is_file() && entry.file_name() == "win_args.txt" {
                if let Ok(rel) = entry.path().strip_prefix(server_dir) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    args.push(format!("@{}", rel_str));
                    args.push("nogui".to_string());
                    return Ok(args);
                }
            }
        }
    }

    // Fallback: look for server.jar or forge*.jar or fabric*.jar
    let candidates = ["server.jar", "fabric-server-launch.jar", "paper.jar"];
    for name in candidates {
        if server_dir.join(name).exists() {
            args.push("-jar".to_string());
            args.push(name.to_string());
            args.push("nogui".to_string());
            return Ok(args);
        }
    }

    // Last resort: any .jar in root
    if let Ok(entries) = std::fs::read_dir(server_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("jar") {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    args.push("-jar".to_string());
                    args.push(name.to_string());
                    args.push("nogui".to_string());
                    return Ok(args);
                }
            }
        }
    }

    Err(anyhow!(
        "サーバーの起動対象（win_args.txt または server.jar）が見つかりませんでした: {}",
        server_dir.display()
    ))
}

pub fn spawn_minecraft_server(
    java_exe: &Path,
    server_dir: &Path,
    ram_gb: u32,
    log_tx: mpsc::UnboundedSender<String>,
) -> Result<ServerHandle> {
    let args = detect_launch_args(server_dir, ram_gb)?;

    let mut cmd = Command::new(java_exe);
    cmd.args(&args)
        .current_dir(server_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .with_context(|| format!("Javaサーバーの起動に失敗しました: {}", java_exe.display()))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow!("サーバーの標準入力を取得できませんでした"))?;

    if let Some(stdout) = child.stdout.take() {
        let tx = log_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = tx.send(line);
            }
        });
    }

    if let Some(stderr) = child.stderr.take() {
        let tx = log_tx;
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = tx.send(format!("[ERR] {}", line));
            }
        });
    }

    Ok(ServerHandle { child, stdin })
}

pub async fn send_server_command(handle: &mut ServerHandle, command: &str) -> Result<()> {
    handle
        .stdin
        .write_all(format!("{}\n", command.trim()).as_bytes())
        .await?;
    handle.stdin.flush().await?;
    Ok(())
}

pub async fn graceful_stop(mut handle: ServerHandle) -> Result<()> {
    let _ = handle.stdin.write_all(b"stop\n").await;
    let _ = handle.stdin.flush().await;

    let wait_res = tokio::time::timeout(std::time::Duration::from_secs(90), handle.child.wait()).await;
    match wait_res {
        Ok(Ok(_status)) => Ok(()),
        Ok(Err(e)) => Err(anyhow!("サーバー終了待機エラー: {}", e)),
        Err(_) => {
            let _ = handle.child.kill().await;
            Err(anyhow!(
                "サーバーの正常終了がタイムアウトしたため強制終了しました"
            ))
        }
    }
}

pub fn ensure_eula_accepted(server_dir: &Path) -> Result<()> {
    let eula = server_dir.join("eula.txt");
    if !eula.exists() {
        std::fs::write(&eula, "eula=true\n")?;
    }
    Ok(())
}

pub fn temp_sync_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("tmp_sync")
}

use anyhow::{Context, Result, anyhow};
use futures_util::StreamExt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const ADOPTIUM_JRE17_URL: &str =
    "https://api.adoptium.net/v3/binary/latest/17/ga/windows/x64/jre/hotspot/normal/eclipse";

pub fn find_managed_java(app_data_dir: &Path) -> Option<PathBuf> {
    let runtime_dir = app_data_dir.join("runtime").join("java17");
    if !runtime_dir.exists() {
        return None;
    }

    let direct = runtime_dir.join("bin").join("java.exe");
    if direct.exists() {
        return Some(direct);
    }

    for entry in WalkDir::new(&runtime_dir).max_depth(3).into_iter().flatten() {
        if entry.file_type().is_file() && entry.file_name() == "java.exe" {
            return Some(entry.into_path());
        }
    }

    None
}

pub async fn ensure_java17<F>(app_data_dir: &Path, mut on_progress: F) -> Result<PathBuf>
where
    F: FnMut(f64, &str),
{
    if let Some(existing) = find_managed_java(app_data_dir) {
        return Ok(existing);
    }

    let runtime_root = app_data_dir.join("runtime");
    let java_dir = runtime_root.join("java17");
    fs::create_dir_all(&runtime_root).context("Failed to create runtime directory")?;

    on_progress(0.0, "Java 17 ランタイムをダウンロード中...");

    let client = reqwest::Client::builder()
        .user_agent("mine-server-craft")
        .build()?;

    let resp = client
        .get(ADOPTIUM_JRE17_URL)
        .send()
        .await
        .context("Java 17 のダウンロード開始に失敗しました")?
        .error_for_status()
        .context("Java 17 ダウンロード応答エラー")?;

    let total = resp.content_length().unwrap_or(0);
    let zip_path = runtime_root.join("jre17_download.zip");
    let mut file = fs::File::create(&zip_path).context("Failed to create temp JRE zip")?;
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.context("JRE ダウンロード中に通信が途切れました")?;
        file.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
        if total > 0 {
            let pct = (downloaded as f64 / total as f64) * 80.0;
            on_progress(
                pct,
                &format!(
                    "Java 17 をダウンロード中 ({:.1} / {:.1} MB)",
                    downloaded as f64 / 1_048_576.0,
                    total as f64 / 1_048_576.0
                ),
            );
        }
    }
    drop(file);

    on_progress(85.0, "Java 17 を展開中...");

    if java_dir.exists() {
        let _ = fs::remove_dir_all(&java_dir);
    }
    fs::create_dir_all(&java_dir)?;

    let zip_path_clone = zip_path.clone();
    let java_dir_clone = java_dir.clone();
    tokio::task::spawn_blocking(move || extract_zip_simple(&zip_path_clone, &java_dir_clone))
        .await??;

    let _ = fs::remove_file(&zip_path);
    on_progress(100.0, "Java 17 の準備が完了しました");

    find_managed_java(app_data_dir)
        .ok_or_else(|| anyhow!("展開後の Java 17 フォルダ内に java.exe が見つかりませんでした"))
}

fn extract_zip_simple(zip_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest_dir.join(enclosed);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
        }
    }
    Ok(())
}

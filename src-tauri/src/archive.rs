use anyhow::{Context, Result, anyhow};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const PRECOMPRESSED_EXTS: &[&str] = &[
    "mca", "mcr", "jar", "zip", "gz", "7z", "png", "jpg", "jpeg", "ogg", "mp3", "dat",
];

fn compression_for_path(path: &Path) -> CompressionMethod {
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        let lower = ext.to_lowercase();
        if PRECOMPRESSED_EXTS.contains(&lower.as_str()) {
            return CompressionMethod::Stored;
        }
    }
    CompressionMethod::Deflated
}

pub fn should_exclude_base_entry(rel_path: &Path) -> bool {
    let Some(first) = rel_path.components().next() else {
        return false;
    };
    let name = first.as_os_str().to_string_lossy().to_lowercase();
    if name == "world"
        || name == "world_prev_local"
        || name == "logs"
        || name == "crash-reports"
        || name == "backups"
        || name == "simplebackups"
        || name == ".playwright-mcp"
        || name == ".git"
        || name == "tmp_sync"
        || name.starts_with("world_backup")
    {
        return true;
    }
    false
}

/// Compute a fast fingerprint of server base files (mods, config, libraries, properties, etc.)
/// to detect whether anything outside `world/` changed during a session.
pub fn compute_base_fingerprint(server_dir: &Path) -> String {
    let mut entries: Vec<(String, u64, u64)> = Vec::new();
    for entry in WalkDir::new(server_dir).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if path == server_dir || !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(server_dir) else {
            continue;
        };
        if should_exclude_base_entry(rel) {
            continue;
        }
        if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
            let lower = fname.to_lowercase();
            if lower == "session.lock"
                || lower == "usercache.json"
                || lower == "usernamecache.json"
                || lower == "eula.txt"
            {
                continue;
            }
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let len = meta.len();
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        entries.push((rel_str, len, mtime));
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0));

    // FNV-1a 64-bit hash
    let mut hash: u64 = 0xcbf29ce484222325;
    for (rel, len, mtime) in entries {
        for b in rel.as_bytes() {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for b in len.to_le_bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for b in mtime.to_le_bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{:016x}", hash)
}

/// Pack a directory into a zip archive and split into parts if larger than `split_size_bytes`.
/// Returns part file paths like `<base_name>.zip.001`, `<base_name>.zip.002`, ...
pub fn pack_and_split<F>(
    source_dir: &Path,
    out_dir: &Path,
    base_name: &str,
    split_size_bytes: u64,
    exclude_base_rules: bool,
    mut on_progress: F,
) -> Result<Vec<PathBuf>>
where
    F: FnMut(f64, String),
{
    if !source_dir.exists() {
        return Err(anyhow!(
            "対象フォルダが見つかりません: {}",
            source_dir.display()
        ));
    }

    fs::create_dir_all(out_dir)?;

    let mut files_to_pack: Vec<(PathBuf, String)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in WalkDir::new(source_dir).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if path == source_dir {
            continue;
        }
        let Ok(rel) = path.strip_prefix(source_dir) else {
            continue;
        };
        if exclude_base_rules && should_exclude_base_entry(rel) {
            continue;
        }
        // Skip lock files that Minecraft might leave behind
        if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
            if fname == "session.lock" {
                continue;
            }
        }
        if entry.file_type().is_file() {
            let meta = entry.metadata().ok();
            total_bytes += meta.map(|m| m.len()).unwrap_or(0);
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            files_to_pack.push((path.to_path_buf(), rel_str));
        }
    }

    if files_to_pack.is_empty() {
        return Err(anyhow!(
            "圧縮対象のファイルがありません: {}",
            source_dir.display()
        ));
    }

    let raw_zip_path = out_dir.join(format!("{}.zip.tmp", base_name));
    {
        let file = File::create(&raw_zip_path)?;
        let mut zip = ZipWriter::new(BufWriter::with_capacity(1024 * 1024, file));
        let mut processed_bytes: u64 = 0;
        let mut buf = vec![0u8; 256 * 1024];

        for (idx, (abs_path, rel_str)) in files_to_pack.iter().enumerate() {
            let method = compression_for_path(abs_path);
            let mut opts = SimpleFileOptions::default()
                .compression_method(method)
                .large_file(true);
            if method == CompressionMethod::Deflated {
                opts = opts.compression_level(Some(1));
            }

            zip.start_file(rel_str, opts)?;
            let mut src = File::open(abs_path)
                .with_context(|| format!("ファイルを開けませんでした: {}", abs_path.display()))?;

            loop {
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                zip.write_all(&buf[..n])?;
                processed_bytes += n as u64;
            }

            if idx % 20 == 0 || idx + 1 == files_to_pack.len() {
                let pct = if total_bytes > 0 {
                    (processed_bytes as f64 / total_bytes as f64) * 80.0
                } else {
                    80.0
                };
                on_progress(
                    pct,
                    format!(
                        "アーカイブ作成中 ({}/{} ファイル)",
                        idx + 1,
                        files_to_pack.len()
                    ),
                );
            }
        }

        zip.finish()?;
    }

    let zip_len = fs::metadata(&raw_zip_path)?.len();
    let max_part = split_size_bytes.max(10 * 1024 * 1024); // min 10MB guard

    if zip_len <= max_part {
        let single_part = out_dir.join(format!("{}.zip.001", base_name));
        if single_part.exists() {
            let _ = fs::remove_file(&single_part);
        }
        fs::rename(&raw_zip_path, &single_part)?;
        on_progress(100.0, "アーカイブ準備完了".to_string());
        return Ok(vec![single_part]);
    }

    on_progress(82.0, "ファイルを分割中...".to_string());

    let mut parts = Vec::new();
    let mut reader = BufReader::with_capacity(1024 * 1024, File::open(&raw_zip_path)?);
    let mut part_idx: usize = 1;
    let mut total_written: u64 = 0;
    let mut buf = vec![0u8; 1024 * 1024];

    loop {
        let part_path = out_dir.join(format!("{}.zip.{:03}", base_name, part_idx));
        let mut writer = BufWriter::with_capacity(1024 * 1024, File::create(&part_path)?);
        let mut part_written: u64 = 0;

        while part_written < max_part {
            let to_read = ((max_part - part_written) as usize).min(buf.len());
            let n = reader.read(&mut buf[..to_read])?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            part_written += n as u64;
            total_written += n as u64;
        }
        writer.flush()?;

        if part_written == 0 {
            let _ = fs::remove_file(&part_path);
            break;
        }

        parts.push(part_path);
        let pct = 80.0 + (total_written as f64 / zip_len as f64) * 20.0;
        on_progress(pct, format!("分割完了: パート {}", part_idx));

        if total_written >= zip_len {
            break;
        }
        part_idx += 1;
    }

    let _ = fs::remove_file(&raw_zip_path);
    Ok(parts)
}

/// Join split zip parts (`.001`, `.002`, ...) and extract into `dest_dir`.
pub fn join_and_extract<F>(
    mut part_files: Vec<PathBuf>,
    work_dir: &Path,
    dest_dir: &Path,
    mut on_progress: F,
) -> Result<()>
where
    F: FnMut(f64, String),
{
    if part_files.is_empty() {
        return Err(anyhow!("展開するアーカイブファイルがありません"));
    }

    part_files.sort();

    let (zip_path, delete_joined) = if part_files.len() == 1 {
        (part_files[0].clone(), false)
    } else {
        on_progress(5.0, format!("{} 個の分割ファイルを結合中...", part_files.len()));
        let joined_path = work_dir.join("joined_archive.zip");
        let mut out = BufWriter::with_capacity(1024 * 1024, File::create(&joined_path)?);
        let mut buf = vec![0u8; 1024 * 1024];

        for (idx, part) in part_files.iter().enumerate() {
            let mut input = BufReader::with_capacity(1024 * 1024, File::open(part)?);
            loop {
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
            }
            let pct = 5.0 + ((idx + 1) as f64 / part_files.len() as f64) * 25.0;
            on_progress(pct, format!("結合中 ({}/{})", idx + 1, part_files.len()));
        }
        out.flush()?;
        (joined_path, true)
    };

    fs::create_dir_all(dest_dir)?;

    let file = File::open(&zip_path)?;
    let mut archive = ZipArchive::new(file).context("ZIPアーカイブの読み込みに失敗しました")?;
    let total_entries = archive.len();

    for i in 0..total_entries {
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
            let mut out_file = File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
        }

        if i % 30 == 0 || i + 1 == total_entries {
            let base = if delete_joined { 30.0 } else { 0.0 };
            let span = 100.0 - base;
            let pct = base + ((i + 1) as f64 / total_entries.max(1) as f64) * span;
            on_progress(pct, format!("展開中 ({}/{})", i + 1, total_entries));
        }
    }

    if delete_joined {
        let _ = fs::remove_file(&zip_path);
    }

    Ok(())
}

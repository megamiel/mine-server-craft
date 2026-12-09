use anyhow::{Context, Result, anyhow};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::io::AsyncReadExt;

pub const STATE_BRANCH: &str = "state";
pub const STATUS_FILE: &str = "status.json";
pub const WORLD_TAG_PREFIX: &str = "world-save-";
pub const BASE_TAG_PREFIX: &str = "server-base-";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub status: String, // "online" | "offline"
    pub host: String,
    pub address: String,
    pub updated_at: String, // RFC3339
    #[serde(default)]
    pub last_saved_by: String,
    #[serde(default)]
    pub last_saved_at: String,
    #[serde(default)]
    pub latest_world_tag: String,
    #[serde(default)]
    pub latest_base_tag: String,
    #[serde(default)]
    pub discord_webhook_url: String,
}

impl Default for ServerStatus {
    fn default() -> Self {
        Self {
            status: "offline".to_string(),
            host: String::new(),
            address: String::new(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            last_saved_by: String::new(),
            last_saved_at: String::new(),
            latest_world_tag: String::new(),
            latest_base_tag: String::new(),
            discord_webhook_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubRelease {
    pub id: u64,
    pub tag_name: String,
    pub name: Option<String>,
    pub created_at: Option<String>,
    pub upload_url: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct RepoInfo {
    default_branch: String,
}

#[derive(Debug, Deserialize)]
struct RefInfo {
    object: RefObject,
}

#[derive(Debug, Deserialize)]
struct RefObject {
    sha: String,
}

#[derive(Debug, Deserialize)]
struct ContentResponse {
    sha: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct PutContentResponse {
    content: PutContentInner,
}

#[derive(Debug, Deserialize)]
struct PutContentInner {
    sha: String,
}

#[derive(Clone)]
pub struct GitHubClient {
    owner: String,
    repo: String,
    token: String,
    api: Client,
    raw_dl: Client,
}

impl GitHubClient {
    pub fn new(owner: &str, repo: &str, token: &str) -> Result<Self> {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static("mine-server-craft"));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
        headers.insert(
            "X-GitHub-Api-Version",
            HeaderValue::from_static("2022-11-28"),
        );
        let auth_val = HeaderValue::from_str(&format!("Bearer {}", token.trim()))
            .context("GitHubトークンに無効な文字が含まれています")?;
        headers.insert(AUTHORIZATION, auth_val);

        let api = Client::builder().default_headers(headers).build()?;
        let raw_dl = Client::builder()
            .user_agent("mine-server-craft")
            .build()?;

        Ok(Self {
            owner: owner.trim().to_string(),
            repo: repo.trim().to_string(),
            token: token.trim().to_string(),
            api,
            raw_dl,
        })
    }

    fn base_url(&self) -> String {
        format!("https://api.github.com/repos/{}/{}", self.owner, self.repo)
    }

    pub async fn test_connection(&self) -> Result<String> {
        let resp = self.api.get(self.base_url()).send().await?;
        if resp.status() == StatusCode::UNAUTHORIZED {
            return Err(anyhow!("GitHubトークンが無効です (401 Unauthorized)"));
        }
        if resp.status() == StatusCode::NOT_FOUND {
            return Err(anyhow!(
                "リポジトリ {}/{} が見つからないか、トークンに権限がありません (404)",
                self.owner,
                self.repo
            ));
        }
        let info: RepoInfo = resp.error_for_status()?.json().await?;
        Ok(info.default_branch)
    }

    /// Ensure the `state` branch exists. Handles completely empty repos gracefully.
    pub async fn ensure_state_branch(&self) -> Result<()> {
        let ref_url = format!("{}/git/ref/heads/{}", self.base_url(), STATE_BRANCH);
        let resp = self.api.get(&ref_url).send().await?;
        if resp.status().is_success() {
            return Ok(());
        }

        // Check repo default branch
        let default_branch = self.test_connection().await?;
        let def_ref_url = format!("{}/git/ref/heads/{}", self.base_url(), default_branch);
        let def_resp = self.api.get(&def_ref_url).send().await?;

        let base_sha = if def_resp.status().is_success() {
            let info: RefInfo = def_resp.json().await?;
            info.object.sha
        } else {
            // Empty repository: bootstrap README.md on default branch first
            let init_url = format!("{}/contents/README.md", self.base_url());
            let body = serde_json::json!({
                "message": "chore: initialize repository for MineServerCraft",
                "content": BASE64.encode("# MineServerCraft Server Storage\n"),
                "branch": default_branch
            });
            self.api
                .put(&init_url)
                .json(&body)
                .send()
                .await?
                .error_for_status()
                .context("空リポジトリの初期化に失敗しました")?;

            let info: RefInfo = self
                .api
                .get(&def_ref_url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            info.object.sha
        };

        // Create `state` branch from base_sha
        let create_ref_url = format!("{}/git/refs", self.base_url());
        let create_body = serde_json::json!({
            "ref": format!("refs/heads/{}", STATE_BRANCH),
            "sha": base_sha
        });
        let create_resp = self.api.post(&create_ref_url).json(&create_body).send().await?;
        // 422 means already created concurrently, which is fine
        if !create_resp.status().is_success() && create_resp.status() != StatusCode::UNPROCESSABLE_ENTITY {
            let text = create_resp.text().await.unwrap_or_default();
            return Err(anyhow!("stateブランチの作成に失敗しました: {}", text));
        }

        Ok(())
    }

    pub async fn get_status(&self) -> Result<(ServerStatus, Option<String>)> {
        let url = format!(
            "{}/contents/{}?ref={}",
            self.base_url(),
            STATUS_FILE,
            STATE_BRANCH
        );
        let resp = self.api.get(&url).send().await?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok((ServerStatus::default(), None));
        }
        let content_resp: ContentResponse = resp
            .error_for_status()
            .context("status.json の取得に失敗しました")?
            .json()
            .await?;

        let cleaned = content_resp.content.replace(['\n', '\r'], "");
        let decoded = BASE64
            .decode(cleaned)
            .context("status.json のデコードに失敗しました")?;
        let status: ServerStatus =
            serde_json::from_slice(&decoded).context("status.json の解析に失敗しました")?;

        Ok((status, Some(content_resp.sha)))
    }

    /// Update status.json with optimistic locking via `expected_sha`.
    /// Returns the new file SHA on success.
    pub async fn update_status(
        &self,
        status: &ServerStatus,
        expected_sha: Option<&str>,
        message: &str,
    ) -> Result<String> {
        self.ensure_state_branch().await?;

        let url = format!("{}/contents/{}", self.base_url(), STATUS_FILE);
        let json_bytes = serde_json::to_vec_pretty(status)?;
        let mut body = serde_json::json!({
            "message": message,
            "content": BASE64.encode(json_bytes),
            "branch": STATE_BRANCH
        });
        if let Some(sha) = expected_sha {
            body["sha"] = serde_json::Value::String(sha.to_string());
        }

        let resp = self.api.put(&url).json(&body).send().await?;
        if resp.status() == StatusCode::CONFLICT {
            return Err(anyhow!(
                "他のプレイヤーが同時にサーバー状態を更新しました。最新状態を再確認してください。"
            ));
        }
        if !resp.status().is_success() {
            let code = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(anyhow!("status.json の更新に失敗しました ({}): {}", code, text));
        }

        let put_resp: PutContentResponse = resp.json().await?;
        Ok(put_resp.content.sha)
    }

    pub async fn list_releases(&self) -> Result<Vec<GitHubRelease>> {
        let url = format!("{}/releases?per_page=50", self.base_url());
        let resp = self.api.get(&url).send().await?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let releases: Vec<GitHubRelease> = resp.error_for_status()?.json().await?;
        Ok(releases)
    }

    pub async fn find_latest_release_by_prefix(
        &self,
        prefix: &str,
    ) -> Result<Option<GitHubRelease>> {
        let releases = self.list_releases().await?;
        Ok(releases
            .into_iter()
            .find(|r| r.tag_name.starts_with(prefix) && !r.assets.is_empty()))
    }

    pub async fn create_release_and_upload<F>(
        &self,
        tag_name: &str,
        title: &str,
        body: &str,
        files: &[PathBuf],
        mut on_progress: F,
    ) -> Result<GitHubRelease>
    where
        F: FnMut(f64, String),
    {
        self.ensure_state_branch().await?;

        let create_url = format!("{}/releases", self.base_url());
        let payload = serde_json::json!({
            "tag_name": tag_name,
            "target_commitish": STATE_BRANCH,
            "name": title,
            "body": body,
            "draft": false,
            "prerelease": false
        });

        let release: GitHubRelease = self
            .api
            .post(&create_url)
            .json(&payload)
            .send()
            .await?
            .error_for_status()
            .context("GitHubリリースの作成に失敗しました")?
            .json()
            .await?;

        let upload_base = release
            .upload_url
            .split('{')
            .next()
            .unwrap_or(&release.upload_url)
            .to_string();

        let total_size: u64 = files
            .iter()
            .filter_map(|p| fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        let mut uploaded_total: u64 = 0;

        for (idx, file_path) in files.iter().enumerate() {
            let file_name = file_path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| anyhow!("不正なファイル名です"))?;
            let file_size = fs::metadata(file_path)?.len();

            on_progress(
                if total_size > 0 {
                    (uploaded_total as f64 / total_size as f64) * 100.0
                } else {
                    0.0
                },
                format!(
                    "アップロード中 ({}/{}) : {} ({:.1} MB)",
                    idx + 1,
                    files.len(),
                    file_name,
                    file_size as f64 / 1_048_576.0
                ),
            );

            let mut f = tokio::fs::File::open(file_path).await?;
            let mut data = Vec::with_capacity(file_size as usize);
            f.read_to_end(&mut data).await?;

            let upload_url = format!("{}?name={}", upload_base, urlencoding(file_name));
            let resp = self
                .api
                .post(&upload_url)
                .header(CONTENT_TYPE, "application/octet-stream")
                .body(data)
                .send()
                .await?;

            if !resp.status().is_success() {
                let code = resp.status();
                let txt = resp.text().await.unwrap_or_default();
                return Err(anyhow!(
                    "アセット {} のアップロードに失敗しました ({}): {}",
                    file_name,
                    code,
                    txt
                ));
            }

            uploaded_total += file_size;
            on_progress(
                if total_size > 0 {
                    (uploaded_total as f64 / total_size as f64) * 100.0
                } else {
                    100.0
                },
                format!("アップロード完了 ({}/{})", idx + 1, files.len()),
            );
        }

        Ok(release)
    }

    pub async fn download_release_assets<F>(
        &self,
        release: &GitHubRelease,
        dest_dir: &Path,
        mut on_progress: F,
    ) -> Result<Vec<PathBuf>>
    where
        F: FnMut(f64, String),
    {
        fs::create_dir_all(dest_dir)?;

        let total_size: u64 = release.assets.iter().map(|a| a.size).sum();
        let mut downloaded_total: u64 = 0;
        let mut paths = Vec::new();

        // Client with no auto-redirect so we can strip Authorization header before hitting S3 signed URL
        let no_redirect = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("mine-server-craft")
            .build()?;

        for (idx, asset) in release.assets.iter().enumerate() {
            let out_path = dest_dir.join(&asset.name);

            let resp = no_redirect
                .get(&asset.url)
                .header(AUTHORIZATION, format!("Bearer {}", self.token))
                .header(ACCEPT, "application/octet-stream")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .send()
                .await?;

            let dl_resp = if resp.status().is_redirection() {
                let loc = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| anyhow!("リダイレクト先URLの取得に失敗しました"))?
                    .to_string();
                self.raw_dl
                    .get(&loc)
                    .send()
                    .await?
                    .error_for_status()?
            } else {
                resp.error_for_status()?
            };

            let mut file = File::create(&out_path)?;
            let mut stream = dl_resp.bytes_stream();

            while let Some(chunk) = stream.next().await {
                let bytes = chunk.context("ダウンロード中に通信エラーが発生しました")?;
                file.write_all(&bytes)?;
                downloaded_total += bytes.len() as u64;

                if total_size > 0 {
                    let pct = (downloaded_total as f64 / total_size as f64) * 100.0;
                    on_progress(
                        pct,
                        format!(
                            "ダウンロード中 ({}/{}) {:.1} / {:.1} MB",
                            idx + 1,
                            release.assets.len(),
                            downloaded_total as f64 / 1_048_576.0,
                            total_size as f64 / 1_048_576.0
                        ),
                    );
                }
            }

            paths.push(out_path);
        }

        Ok(paths)
    }

    pub async fn cleanup_old_world_releases(&self, keep_count: usize) -> Result<usize> {
        self.cleanup_old_releases_by_prefix(WORLD_TAG_PREFIX, keep_count)
            .await
    }

    pub async fn cleanup_old_base_releases(&self, keep_count: usize) -> Result<usize> {
        self.cleanup_old_releases_by_prefix(BASE_TAG_PREFIX, keep_count)
            .await
    }

    async fn cleanup_old_releases_by_prefix(
        &self,
        prefix: &str,
        keep_count: usize,
    ) -> Result<usize> {
        let releases = self.list_releases().await?;
        let mut matched: Vec<GitHubRelease> = releases
            .into_iter()
            .filter(|r| r.tag_name.starts_with(prefix))
            .collect();

        // Newest tag first (YYYYMMDD-HHMMSS sorts lexicographically)
        matched.sort_by(|a, b| b.tag_name.cmp(&a.tag_name));

        if matched.len() <= keep_count {
            return Ok(0);
        }

        let mut deleted = 0;
        for old in matched.into_iter().skip(keep_count) {
            let rel_url = format!("{}/releases/{}", self.base_url(), old.id);
            let _ = self.api.delete(&rel_url).send().await;

            let tag_url = format!("{}/git/refs/tags/{}", self.base_url(), old.tag_name);
            let _ = self.api.delete(&tag_url).send().await;
            deleted += 1;
        }

        Ok(deleted)
    }
}

fn urlencoding(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

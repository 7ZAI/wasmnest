//! 浏览器组件的分发与安装（锁解析 / 下载校验 / 解包落盘）。
//!
//! 组件来源只认 `browser-runtime.lock.json` 的 `bytes` / `sha256`，不猜「最新版」；
//! 本模块只负责「装好组件」，不碰 sidecar 进程与渲染编排。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use wasmnest_server_browser::error::{BrowserError, BrowserErrorKind};

/// 组件准备预算：下载 / 校验 / 解包。慢网不该被判成站点超时。
const INSTALL_BUDGET: Duration = Duration::from_secs(600);
/// 浏览器组件的唯一允许变体。
const ALLOWED_VARIANT: &str = "default-render";

/// 组件锁：只认已验证平台的字节数与摘要。
#[derive(Debug, Deserialize)]
pub(super) struct ComponentLock {
    schema: u32,
    obscura: ObscuraMeta,
    #[serde(default)]
    artifacts: std::collections::HashMap<String, Artifact>,
}

#[derive(Debug, Deserialize)]
struct ObscuraMeta {
    version: String,
    license: String,
    variant: String,
    #[serde(rename = "releaseApi")]
    release_api: String,
}

#[derive(Debug, Deserialize)]
struct Artifact {
    asset: String,
    bytes: u64,
    sha256: String,
    archive: String,
    entry: String,
}

/// 已安装组件的位置。
#[derive(Debug, Clone)]
pub(super) struct RuntimeLayout {
    pub(super) entry: PathBuf,
    pub(super) version: String,
}

/// 组件安装面：安装根 / 锁路径 / 准备预算。
pub(super) struct ComponentStore {
    root: PathBuf,
    lock_path: Option<PathBuf>,
    install_budget: Duration,
}

impl ComponentStore {
    pub(super) fn new(root: PathBuf, lock_path: Option<PathBuf>) -> Self {
        Self {
            root,
            lock_path,
            install_budget: INSTALL_BUDGET,
        }
    }

    pub(super) fn install_budget(&self) -> Duration {
        self.install_budget
    }

    pub(super) fn read_lock(&self) -> Result<ComponentLock, BrowserError> {
        let Some(path) = &self.lock_path else {
            return Err(BrowserError::new(
                BrowserErrorKind::Unsupported,
                "browser-runtime.lock.json is not available",
            ));
        };
        let text = std::fs::read_to_string(path).map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unsupported,
                format!("cannot read browser component lock: {error}"),
            )
        })?;
        let lock: ComponentLock = serde_json::from_str(&text).map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unsupported,
                format!("browser component lock is malformed: {error}"),
            )
        })?;
        if lock.schema == 0 {
            return Err(BrowserError::new(
                BrowserErrorKind::Unsupported,
                "browser component lock has no valid schema",
            ));
        }
        if lock.obscura.variant != ALLOWED_VARIANT {
            return Err(BrowserError::new(
                BrowserErrorKind::Unsupported,
                format!(
                    "browser component variant '{}' is not allowed; only '{ALLOWED_VARIANT}' is supported",
                    lock.obscura.variant
                ),
            ));
        }
        Ok(lock)
    }

    /// 确保组件已安装；命中 `.complete` 且入口存在时零网络。
    pub(super) async fn ensure_installed(&self, lock: &ComponentLock) -> Result<RuntimeLayout, BrowserError> {
        let key = platform_key();
        let Some(artifact) = lock.artifacts.get(&key) else {
            return Err(BrowserError::new(
                BrowserErrorKind::Unsupported,
                format!("no browser component asset for {key}"),
            ));
        };
        let dir = self.root.join(&lock.obscura.version).join(&key);
        let entry = dir.join(&artifact.entry);
        if dir.join(".complete").is_file() && entry.is_file() {
            return Ok(RuntimeLayout {
                entry,
                version: lock.obscura.version.clone(),
            });
        }

        let parent = dir.parent().unwrap_or(&self.root).to_path_buf();
        tokio::fs::create_dir_all(&parent).await.map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("cannot create browser component directory: {error}"),
            )
        })?;
        let temp = tempfile::Builder::new()
            .prefix(".download-")
            .tempdir_in(&parent)
            .map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot create browser download directory: {error}"),
                )
            })?;
        let temp_path = temp.path().to_path_buf();

        let url = download_url(&lock.obscura.release_api, &artifact.asset)?;
        self.download_and_verify(artifact, &url, &temp_path).await?;
        extract_archive(artifact, &temp_path)?;
        write_notice(&temp_path, &lock.obscura, artifact)?;
        tokio::fs::write(temp_path.join(".complete"), b"ok")
            .await
            .map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot finalize browser component: {error}"),
                )
            })?;
        if dir.exists() {
            tokio::fs::remove_dir_all(&dir).await.map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot replace browser component: {error}"),
                )
            })?;
        }
        tokio::fs::rename(&temp_path, &dir).await.map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("cannot install browser component: {error}"),
            )
        })?;
        std::mem::forget(temp);

        let entry = dir.join(&artifact.entry);
        if !entry.is_file() {
            return Err(BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!(
                    "browser component entry '{}' is missing after extraction",
                    artifact.entry
                ),
            ));
        }
        tracing::info!(
            version = %lock.obscura.version,
            bytes = artifact.bytes,
            sha256 = %artifact.sha256,
            "browser runtime installed"
        );
        Ok(RuntimeLayout {
            entry,
            version: lock.obscura.version.clone(),
        })
    }

    async fn download_and_verify(&self, artifact: &Artifact, url: &str, dir: &Path) -> Result<(), BrowserError> {
        let client = build_download_client()?;
        let response = client.get(url).send().await.map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("browser component download failed: {error}"),
            )
        })?;
        if !response.status().is_success() {
            return Err(BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("browser component download returned HTTP {}", response.status()),
            ));
        }

        let target = dir.join(&artifact.asset);
        let mut file = std::fs::File::create(&target).map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("cannot create browser component file: {error}"),
            )
        })?;
        let mut hasher = Sha256::new();
        let mut total = 0_u64;
        let mut stream = response;
        while let Some(chunk) = stream.chunk().await.map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("browser component stream failed: {error}"),
            )
        })? {
            total += chunk.len() as u64;
            if total > artifact.bytes {
                return Err(BrowserError::new(
                    BrowserErrorKind::TooLarge,
                    format!("browser component exceeded locked size {} bytes", artifact.bytes),
                ));
            }
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot write browser component: {error}"),
                )
            })?;
        }
        drop(file);
        if total != artifact.bytes {
            return Err(BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!(
                    "browser component size mismatch: expected {}, got {total}",
                    artifact.bytes
                ),
            ));
        }
        let actual = format!("{:x}", hasher.finalize());
        if !actual.eq_ignore_ascii_case(&artifact.sha256) {
            let _ = std::fs::remove_file(&target);
            return Err(BrowserError::new(
                BrowserErrorKind::Unavailable,
                "browser component sha256 mismatch; download removed",
            ));
        }
        Ok(())
    }
}

pub(super) fn resolve_lock_path(app: Option<&tauri::AppHandle>) -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("WASMNEST_BROWSER_RUNTIME_LOCK") {
        if !raw.trim().is_empty() {
            return Some(PathBuf::from(raw));
        }
    }
    if let Some(app) = app {
        use tauri::Manager;
        if let Ok(dir) = app.path().resource_dir() {
            let candidate = dir.join("browser-runtime.lock.json");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../browser-runtime.lock.json");
    dev.is_file().then_some(dev)
}

pub(super) fn platform_key() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

pub(super) fn download_url(release_api: &str, asset: &str) -> Result<String, BrowserError> {
    // 测试与镜像站可覆盖下载基址；信任源仍是 lock 的 bytes / sha256，不因基址改变。
    if let Ok(base) = std::env::var("WASMNEST_BROWSER_RUNTIME_BASE_URL") {
        let base = base.trim().trim_end_matches('/');
        if !base.is_empty() {
            return Ok(format!("{base}/{asset}"));
        }
    }
    let marker = "/repos/";
    let Some(rest) = release_api.split(marker).nth(1) else {
        return Err(BrowserError::new(
            BrowserErrorKind::Unsupported,
            "browser component lock has no usable release API",
        ));
    };
    let mut parts = rest.split('/');
    let owner = parts.next().unwrap_or_default();
    let repo = parts.next().unwrap_or_default();
    let tag = parts
        .collect::<Vec<_>>()
        .split(|part| *part == "tags")
        .nth(1)
        .and_then(|tail| tail.first().copied())
        .unwrap_or_default();
    if owner.is_empty() || repo.is_empty() || tag.is_empty() {
        return Err(BrowserError::new(
            BrowserErrorKind::Unsupported,
            "browser component lock has an incomplete release API",
        ));
    }
    Ok(format!(
        "https://github.com/{owner}/{repo}/releases/download/{tag}/{asset}"
    ))
}

fn build_download_client() -> Result<reqwest::Client, BrowserError> {
    let mut builder = reqwest::Client::builder();
    if let Some(proxy) = crate::download_proxy::resolve() {
        builder = builder.proxy(reqwest::Proxy::all(&proxy).map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("browser download proxy is invalid: {error}"),
            )
        })?);
    }
    builder.build().map_err(|error| {
        BrowserError::new(
            BrowserErrorKind::Unavailable,
            format!("browser download client unavailable: {error}"),
        )
    })
}

fn extract_archive(artifact: &Artifact, dir: &Path) -> Result<(), BrowserError> {
    let archive = dir.join(&artifact.asset);
    match artifact.archive.as_str() {
        "tar.gz" => {
            let file = std::fs::File::open(&archive).map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot open browser component archive: {error}"),
                )
            })?;
            let decoder = flate2::read::GzDecoder::new(file);
            let mut tar = tar::Archive::new(decoder);
            tar.unpack(dir).map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot extract browser component archive: {error}"),
                )
            })?;
        }
        "zip" => {
            let file = std::fs::File::open(&archive).map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot open browser component archive: {error}"),
                )
            })?;
            let mut zip = zip::ZipArchive::new(file).map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot read browser component archive: {error}"),
                )
            })?;
            zip.extract(dir).map_err(|error| {
                BrowserError::new(
                    BrowserErrorKind::Unavailable,
                    format!("cannot extract browser component archive: {error}"),
                )
            })?;
        }
        other => {
            return Err(BrowserError::new(
                BrowserErrorKind::Unsupported,
                format!("browser component archive '{other}' is not supported"),
            ))
        }
    }
    Ok(())
}

fn write_notice(dir: &Path, meta: &ObscuraMeta, artifact: &Artifact) -> Result<(), BrowserError> {
    let notice = format!(
        "Obscura {}\nSource: {}\nsha256: {}\nLicense: {}\nModifications: none\n",
        meta.version, meta.release_api, artifact.sha256, meta.license
    );
    std::fs::write(dir.join("NOTICE"), notice).map_err(|error| {
        BrowserError::new(
            BrowserErrorKind::Unavailable,
            format!("cannot write browser component notice: {error}"),
        )
    })
}

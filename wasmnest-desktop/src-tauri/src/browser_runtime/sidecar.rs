//! 浏览器 sidecar 进程生命周期（每插件独立 profile / 端口 / CDP 就绪等待）。
//!
//! sidecar 只绑 `127.0.0.1`，每插件独立 `storage-dir`，退出即回收；异常退出遗留
//! 进程由 run 文件在启动前回收。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use std::time::Duration;

use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use wasmnest_server_browser::error::{BrowserError, BrowserErrorKind};

use super::component_store::RuntimeLayout;

/// 等待 sidecar CDP 端点就绪的上限。
const SIDECAR_READY_TIMEOUT: Duration = Duration::from_secs(15);

/// sidecar 句柄：进程、端点与 profile 目录。
struct Sidecar {
    child: Child,
    ws_url: String,
    port: u16,
    profile: PathBuf,
    pid: u32,
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        // 同步路径的兜底：真正的优雅退出在 `shutdown` 里做，这里只保证进程不残留。
        let _ = self.child.start_kill();
    }
}

/// 每插件 sidecar 管理器：启动复用 / 退出回收 / 孤儿清理。
pub(super) struct SidecarManager {
    root: PathBuf,
    sidecars: Mutex<HashMap<String, Sidecar>>,
}

impl SidecarManager {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            root,
            sidecars: Mutex::new(HashMap::new()),
        }
    }

    /// 退出回收：终止全部 sidecar 并删除临时 profile。
    pub(super) async fn shutdown(&self) {
        let mut map = self.sidecars.lock().await;
        for (_, mut sidecar) in map.drain() {
            let _ = sidecar.child.kill().await;
            let _ = tokio::fs::remove_file(self.run_file(sidecar.pid)).await;
            let _ = tokio::fs::remove_dir_all(&sidecar.profile).await;
        }
    }

    fn run_file(&self, pid: u32) -> PathBuf {
        self.root.join("run").join(format!("{pid}.json"))
    }

    /// 启动前回收异常退出遗留的 sidecar：run 文件里不在当前存活集合的 pid 一律终止。
    async fn reap_orphans(&self) {
        let run_dir = self.root.join("run");
        let Ok(mut entries) = tokio::fs::read_dir(&run_dir).await else {
            return;
        };
        let live: HashSet<u32> = {
            let map = self.sidecars.lock().await;
            map.values().map(|sidecar| sidecar.pid).collect()
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            let Ok(text) = tokio::fs::read_to_string(&path).await else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(pid) = value.get("pid").and_then(Value::as_u64) else {
                continue;
            };
            let pid = pid as u32;
            if pid != 0 && !live.contains(&pid) {
                terminate_pid(pid);
                tracing::info!(pid, "reclaimed orphan browser sidecar");
            }
            let _ = tokio::fs::remove_file(&path).await;
        }
    }

    async fn record_sidecar(&self, sidecar: &Sidecar) {
        if sidecar.pid == 0 {
            return;
        }
        let run_dir = self.root.join("run");
        if tokio::fs::create_dir_all(&run_dir).await.is_err() {
            return;
        }
        let payload = json!({
            "pid": sidecar.pid,
            "port": sidecar.port,
            "profile": sidecar.profile,
            "startedAt": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_millis() as u64)
                .unwrap_or_default(),
        });
        if let Err(error) = tokio::fs::write(self.run_file(sidecar.pid), payload.to_string()).await {
            tracing::warn!(error = %error, "cannot record browser sidecar pid file");
        }
    }

    /// 取（必要时启动）该插件的 sidecar CDP 端点。
    pub(super) async fn sidecar_url(&self, plugin_id: &str, layout: &RuntimeLayout) -> Result<String, BrowserError> {
        self.reap_orphans().await;
        let mut map = self.sidecars.lock().await;
        if let Some(sidecar) = map.get_mut(plugin_id) {
            match sidecar.child.try_wait() {
                Ok(None) => return Ok(sidecar.ws_url.clone()),
                _ => {
                    let mut exited = map.remove(plugin_id).expect("sidecar was just observed");
                    let _ = exited.child.start_kill();
                    tracing::info!(plugin_id = %plugin_id, outcome = "exit", "browser sidecar exited");
                }
            }
        }
        let profile = self.root.join("profiles").join(plugin_id);
        let sidecar = spawn_sidecar(&layout.entry, &profile).await?;
        self.record_sidecar(&sidecar).await;
        let url = sidecar.ws_url.clone();
        tracing::info!(
            plugin_id = %plugin_id,
            version = %layout.version,
            port = sidecar.port,
            "browser sidecar started"
        );
        map.insert(plugin_id.to_string(), sidecar);
        Ok(url)
    }

    pub(super) async fn forget(&self, plugin_id: &str) {
        let mut map = self.sidecars.lock().await;
        if let Some(mut sidecar) = map.remove(plugin_id) {
            let _ = sidecar.child.kill().await;
        }
    }
}

async fn spawn_sidecar(entry: &Path, profile: &Path) -> Result<Sidecar, BrowserError> {
    tokio::fs::create_dir_all(profile).await.map_err(|error| {
        BrowserError::new(
            BrowserErrorKind::Unavailable,
            format!("cannot create browser profile: {error}"),
        )
    })?;
    let port = probe_port().await?;
    let mut child = Command::new(entry)
        .arg("serve")
        .arg("--port")
        .arg(port.to_string())
        .arg("--storage-dir")
        .arg(profile)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("cannot start browser sidecar: {error}"),
            )
        })?;
    let ws_url = wait_for_cdp(port, &mut child).await?;
    let pid = child.id().unwrap_or(0);
    Ok(Sidecar {
        child,
        ws_url,
        port,
        profile: profile.to_path_buf(),
        pid,
    })
}

/// 终止遗留进程：只用于 run 文件里确认不属于当前运行时的 pid。
fn terminate_pid(pid: u32) {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .status();
    }
}

async fn probe_port() -> Result<u16, BrowserError> {
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|error| {
        BrowserError::new(
            BrowserErrorKind::Unavailable,
            format!("cannot reserve browser sidecar port: {error}"),
        )
    })?;
    let port = listener
        .local_addr()
        .map_err(|error| {
            BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("cannot read browser sidecar port: {error}"),
            )
        })?
        .port();
    drop(listener);
    Ok(port)
}

async fn wait_for_cdp(port: u16, child: &mut Child) -> Result<String, BrowserError> {
    let client = reqwest::Client::new();
    let deadline = tokio::time::Instant::now() + SIDECAR_READY_TIMEOUT;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(BrowserError::new(
                BrowserErrorKind::Unavailable,
                format!("browser sidecar exited before CDP was ready: {status}"),
            ));
        }
        let response = client
            .get(format!("http://127.0.0.1:{port}/json/version"))
            .timeout(Duration::from_secs(2))
            .send()
            .await;
        if let Ok(response) = response {
            if response.status().is_success() {
                if let Ok(text) = response.text().await {
                    if let Ok(value) = serde_json::from_str::<Value>(&text) {
                        if let Some(url) = value.get("webSocketDebuggerUrl").and_then(Value::as_str) {
                            return Ok(url.to_string());
                        }
                    }
                }
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(BrowserError::new(
                BrowserErrorKind::Unavailable,
                "browser sidecar did not expose a CDP endpoint",
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

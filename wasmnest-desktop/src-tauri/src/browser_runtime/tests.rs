//! 浏览器运行时单测：纯函数（锁 / URL / 平台键）+ 需要真实组件的 `#[ignore]` 冒烟。

use std::path::PathBuf;

use serde_json::{json, Value};

use wasmnest_server_browser::error::BrowserErrorKind;
use wasmnest_server_browser::model::{CaptureSpec, ImageFormat, WaitUntil};
use wasmnest_server_browser::ports::RenderRequest;

use super::component_store::{download_url, platform_key};
use super::*;

#[test]
fn platform_key_is_lowercase_os_and_arch() {
    let key = platform_key();
    assert!(key.starts_with(std::env::consts::OS));
    assert!(!key.contains(' '));
}

#[test]
fn download_url_is_derived_from_release_api() {
    let url = download_url(
        "https://api.github.com/repos/h4ckf0r0day/obscura/releases/tags/v0.2.7",
        "obscura-x86_64-linux.tar.gz",
    )
    .expect("url");
    assert_eq!(
        url,
        "https://github.com/h4ckf0r0day/obscura/releases/download/v0.2.7/obscura-x86_64-linux.tar.gz"
    );
}

#[test]
fn non_default_variant_is_rejected_before_any_download() {
    let dir = tempfile::tempdir().expect("tempdir");
    let lock_path = dir.path().join("browser-runtime.lock.json");
    std::fs::write(
        &lock_path,
        r#"{
            "schema": 1,
            "obscura": {
                "version": "0.2.7",
                "license": "Apache-2.0",
                "variant": "stealth",
                "releaseApi": "https://api.github.com/repos/h4ckf0r0day/obscura/releases/tags/v0.2.7"
            },
            "artifacts": {}
        }"#,
    )
    .expect("write lock");
    let runtime = BrowserRuntime::new(dir.path().join("runtime"), Some(lock_path));
    let error = runtime.store.read_lock().expect_err("variant must be rejected");
    assert_eq!(error.kind(), BrowserErrorKind::Unsupported);
    assert!(error.to_string().contains("default-render"));
}

/// 真实组件冒烟：需要本机已安装 Obscura，并由环境变量指向运行时缓存。
///
/// 运行方式：
/// `WASMNEST_BROWSER_RUNTIME_ROOT=… WASMNEST_BROWSER_RUNTIME_LOCK=… \
///  cargo test --lib browser_runtime::tests::renders_a_real_page -- --ignored`
#[test]
#[ignore = "requires a real obscura component in the runtime cache"]
fn renders_a_real_page() {
    let root = std::env::var("WASMNEST_BROWSER_RUNTIME_ROOT")
        .map(PathBuf::from)
        .expect("WASMNEST_BROWSER_RUNTIME_ROOT");
    let lock = std::env::var("WASMNEST_BROWSER_RUNTIME_LOCK")
        .map(PathBuf::from)
        .expect("WASMNEST_BROWSER_RUNTIME_LOCK");
    let runtime = BrowserRuntime::new(root, Some(lock));
    let url = url::Url::parse("https://example.com/").expect("url");
    let request = RenderRequest {
        url: &url,
        wait_until: WaitUntil::DomContentLoaded,
        timeout_ms: 30_000,
        script: Some("(() => JSON.stringify({ title: document.title }))()"),
        capture: None,
    };
    let page = runtime.render("com.wasmnest.news", &request).expect("render");
    assert_eq!(page.status, 200);
    let payload = page.payload.expect("payload");
    assert!(payload.contains("Example Domain"), "payload: {payload}");
}

/// 真实截图：整页快照必须返回 data URL 与像素尺寸，且不执行提取脚本。
#[test]
#[ignore = "requires a real obscura component in the runtime cache"]
fn captures_a_real_page() {
    let root = std::env::var("WASMNEST_BROWSER_RUNTIME_ROOT")
        .map(PathBuf::from)
        .expect("WASMNEST_BROWSER_RUNTIME_ROOT");
    let lock = std::env::var("WASMNEST_BROWSER_RUNTIME_LOCK")
        .map(PathBuf::from)
        .expect("WASMNEST_BROWSER_RUNTIME_LOCK");
    let runtime = BrowserRuntime::new(root, Some(lock));
    let url = url::Url::parse("https://example.com/").expect("url");
    let request = RenderRequest {
        url: &url,
        wait_until: WaitUntil::DomContentLoaded,
        timeout_ms: 30_000,
        script: None,
        capture: Some(CaptureSpec {
            full_page: true,
            width: 1_200,
            format: ImageFormat::Jpeg,
            quality: 72,
        }),
    };
    let page = runtime.render("com.wasmnest.news", &request).expect("capture");
    assert!(page.payload.is_none());
    let captured = page.captured.expect("snapshot");
    assert!(captured.image.starts_with("data:image/jpeg;base64,"));
    assert_eq!(captured.width, 1_200);
    assert!(captured.height > 0);
}

/// 私网目标在导航前被拒绝：即使组件已就绪，也不得启动一次私网请求。
#[test]
#[ignore = "requires a real obscura component in the runtime cache"]
fn rejects_private_targets_before_navigation() {
    let root = std::env::var("WASMNEST_BROWSER_RUNTIME_ROOT")
        .map(PathBuf::from)
        .expect("WASMNEST_BROWSER_RUNTIME_ROOT");
    let lock = std::env::var("WASMNEST_BROWSER_RUNTIME_LOCK")
        .map(PathBuf::from)
        .expect("WASMNEST_BROWSER_RUNTIME_LOCK");
    let runtime = BrowserRuntime::new(root, Some(lock));
    let url = url::Url::parse("http://127.0.0.1:9/").expect("url");
    let request = RenderRequest {
        url: &url,
        wait_until: WaitUntil::DomContentLoaded,
        timeout_ms: 30_000,
        script: Some("(() => null)()"),
        capture: None,
    };
    let error = runtime
        .render("com.wasmnest.news", &request)
        .expect_err("private target");
    assert_eq!(error.kind(), BrowserErrorKind::BlockedPrivate);
}

/// 组件失败分类：篡改摘要、超字节、离线三例都必须落到稳定分类，且不留下安装目录。
#[test]
#[ignore = "uses a local HTTP fixture and process-wide env override"]
fn artifact_failure_classes_are_stable() {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    fn serve_once(body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("addr");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buffer = [0_u8; 1024];
            let _ = stream.read(&mut buffer);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
        });
        (format!("http://{address}"), handle)
    }

    fn run_case(name: &str, base: &str, bytes: u64, sha256: &str) -> BrowserErrorKind {
        std::env::set_var("WASMNEST_BROWSER_RUNTIME_BASE_URL", base);
        let dir = tempfile::tempdir().expect("tempdir");
        let lock_path = dir.path().join("lock.json");
        let key = platform_key();
        let mut artifacts = serde_json::Map::new();
        artifacts.insert(
            key.clone(),
            json!({
                "asset": "fixture.tar.gz",
                "bytes": bytes,
                "sha256": sha256,
                "archive": "tar.gz",
                "entry": "obscura"
            }),
        );
        let lock = json!({
            "schema": 1,
            "obscura": {
                "version": "0.2.7",
                "license": "Apache-2.0",
                "variant": "default-render",
                "releaseApi": "https://api.github.com/repos/h4ckf0r0day/obscura/releases/tags/v0.2.7"
            },
            "artifacts": Value::Object(artifacts)
        });
        std::fs::write(&lock_path, lock.to_string()).expect("lock");
        let runtime = BrowserRuntime::new(dir.path().join("runtime"), Some(lock_path));
        let parsed = runtime.store.read_lock().expect("read lock");
        let error =
            wasmnest_wasm_core::runtime_util::block_on_async(runtime.store.ensure_installed(&parsed)).expect_err(name);
        assert!(
            !dir.path().join("runtime").join("0.2.7").join(&key).exists(),
            "{name}: 失败后不得留下安装目录"
        );
        error.kind()
    }

    let body = b"not a real tar.gz".to_vec();
    let (base, handle) = serve_once(body.clone());
    assert_eq!(
        run_case("sha256 mismatch", &base, body.len() as u64, &"0".repeat(64)),
        BrowserErrorKind::Unavailable
    );
    handle.join().expect("server");

    let (base, handle) = serve_once(body.clone());
    assert_eq!(
        run_case("oversized", &base, (body.len() - 1) as u64, &"0".repeat(64)),
        BrowserErrorKind::TooLarge
    );
    handle.join().expect("server");

    assert_eq!(
        run_case("offline", "http://127.0.0.1:1", body.len() as u64, &"0".repeat(64)),
        BrowserErrorKind::Unavailable
    );
    std::env::remove_var("WASMNEST_BROWSER_RUNTIME_BASE_URL");
}

/// 首次安装路径：从本地镜像下载真实资产，完成校验、解包、NOTICE 与 `.complete`。
#[test]
#[ignore = "requires a local HTTP mirror of the real obscura asset"]
fn installs_from_local_fixture_and_writes_notice() {
    let base = std::env::var("WASMNEST_BROWSER_FIXTURE_BASE").expect("WASMNEST_BROWSER_FIXTURE_BASE");
    let asset = std::env::var("WASMNEST_BROWSER_FIXTURE_ASSET").expect("WASMNEST_BROWSER_FIXTURE_ASSET");
    let bytes: u64 = std::env::var("WASMNEST_BROWSER_FIXTURE_BYTES")
        .expect("WASMNEST_BROWSER_FIXTURE_BYTES")
        .parse()
        .expect("bytes");
    let sha256 = std::env::var("WASMNEST_BROWSER_FIXTURE_SHA256").expect("WASMNEST_BROWSER_FIXTURE_SHA256");
    std::env::set_var("WASMNEST_BROWSER_RUNTIME_BASE_URL", &base);

    let dir = tempfile::tempdir().expect("tempdir");
    let lock_path = dir.path().join("lock.json");
    let key = platform_key();
    let mut artifacts = serde_json::Map::new();
    artifacts.insert(
        key.clone(),
        json!({
            "asset": asset,
            "bytes": bytes,
            "sha256": sha256,
            "archive": "tar.gz",
            "entry": "obscura"
        }),
    );
    let lock = json!({
        "schema": 1,
        "obscura": {
            "version": "0.2.7",
            "license": "Apache-2.0",
            "variant": "default-render",
            "releaseApi": "https://api.github.com/repos/h4ckf0r0day/obscura/releases/tags/v0.2.7"
        },
        "artifacts": Value::Object(artifacts)
    });
    std::fs::write(&lock_path, lock.to_string()).expect("lock");

    let runtime = BrowserRuntime::new(dir.path().join("runtime"), Some(lock_path));
    let parsed = runtime.store.read_lock().expect("read lock");
    let layout =
        wasmnest_wasm_core::runtime_util::block_on_async(runtime.store.ensure_installed(&parsed)).expect("install");
    assert!(layout.entry.is_file(), "entry 缺失: {}", layout.entry.display());

    let install_dir = dir.path().join("runtime").join("0.2.7").join(&key);
    assert!(install_dir.join(".complete").is_file(), ".complete 缺失");
    let notice = std::fs::read_to_string(install_dir.join("NOTICE")).expect("NOTICE");
    assert!(notice.contains("Obscura 0.2.7"), "NOTICE: {notice}");
    assert!(notice.contains("Apache-2.0"), "NOTICE: {notice}");
    assert!(notice.contains(&sha256), "NOTICE: {notice}");
    std::env::remove_var("WASMNEST_BROWSER_RUNTIME_BASE_URL");
}

/// 脚本返回串超过 evaluate 上限时按 `browser.too-large` 收敛，不回传大载荷。
#[test]
#[ignore = "requires a real obscura component in the runtime cache"]
fn rejects_oversized_payload() {
    let root = std::env::var("WASMNEST_BROWSER_RUNTIME_ROOT")
        .map(PathBuf::from)
        .expect("WASMNEST_BROWSER_RUNTIME_ROOT");
    let lock = std::env::var("WASMNEST_BROWSER_RUNTIME_LOCK")
        .map(PathBuf::from)
        .expect("WASMNEST_BROWSER_RUNTIME_LOCK");
    let runtime = BrowserRuntime::new(root, Some(lock));
    let url = url::Url::parse("https://example.com/").expect("url");
    let request = RenderRequest {
        url: &url,
        wait_until: WaitUntil::DomContentLoaded,
        timeout_ms: 30_000,
        script: Some("(() => 'x'.repeat(4 * 1024 * 1024 + 1))()"),
        capture: None,
    };
    let error = runtime
        .render("com.wasmnest.news", &request)
        .expect_err("oversized payload");
    assert_eq!(error.kind(), BrowserErrorKind::TooLarge);
}

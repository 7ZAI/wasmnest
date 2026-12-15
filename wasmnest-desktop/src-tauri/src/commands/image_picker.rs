//! 宿主侧图片选取与校验的公共实现（终端背景图 / 壳壁纸共用）
//!
//! 两域的共同点：源路径只能由宿主原生对话框产生（前端不持有 fs 权限、不传任意
//! 路径），校验只认绝对路径 + 白名单扩展名 + 大小上限。差异（文件名前缀 / 清理
//! 策略 / 错误码）留在各自域，不把产品语义塞进公共件。

use std::path::{Path, PathBuf};

use tauri_plugin_dialog::DialogExt;

use crate::AppError;

/// 原生取图对话框（Rust 侧发起：前端不持有 fs 权限，也不传任意路径给命令）
pub(super) async fn pick_image_file(
    app_handle: &tauri::AppHandle,
    extensions: &[&str],
    log_label: &'static str,
) -> crate::Result<Option<PathBuf>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app_handle
        .dialog()
        .file()
        .add_filter("Images", extensions)
        .pick_file(move |selection| {
            if tx.send(selection).is_err() {
                tracing::debug!("{log_label}: receiver dropped before dialog completed");
            }
        });
    match rx.await {
        Ok(Some(file_path)) => file_path
            .into_path()
            .map(Some)
            .map_err(|e| AppError::InvalidInput(format!("{log_label}: 图片路径转换失败: {e}"))),
        // 用户取消（与失败可区分：None，不回错误）
        Ok(None) => Ok(None),
        Err(e) => Err(AppError::Internal(format!("{log_label}: dialog channel closed: {e}"))),
    }
}

/// 校验图片源（纯函数，可单测）：绝对路径、白名单扩展名、常规文件、非空、大小上限。
///
/// `label` 只进错误文案（「背景图片」/「壁纸」）；`invalid` 决定错误码归属
/// （终端背景图用 `InvalidInput`，壳壁纸用用户面错误码 `shell.wallpaper.invalid`）。
pub(super) fn validate_image_source(
    source: &Path,
    extensions: &[&str],
    max_bytes: u64,
    label: &str,
    invalid: fn(String) -> AppError,
) -> crate::Result<(PathBuf, String)> {
    if !source.is_absolute() {
        return Err(invalid(format!("{label}必须是绝对路径: {}", source.display())));
    }

    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .ok_or_else(|| invalid(format!("文件缺少扩展名，无法识别{label}格式: {}", source.display())))?;
    if !extensions.contains(&ext.as_str()) {
        return Err(invalid(format!("不支持的{label}格式: {ext}")));
    }

    let metadata =
        std::fs::metadata(source).map_err(|e| invalid(format!("读取{label}文件信息失败 {}: {e}", source.display())))?;
    if !metadata.is_file() {
        return Err(invalid(format!("{label}来源不是文件: {}", source.display())));
    }
    if metadata.len() == 0 {
        return Err(invalid(format!("{label}文件为空: {}", source.display())));
    }
    if metadata.len() > max_bytes {
        return Err(invalid(format!(
            "{label}文件过大（{} 字节），上限 {} 字节",
            metadata.len(),
            max_bytes
        )));
    }

    Ok((source.to_path_buf(), ext))
}

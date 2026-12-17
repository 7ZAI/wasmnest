//! 插件命令桥注册与身份门形状锁
//!
//! 命令面按域拆分在 `src/plugin/commands/*.rs`（原单文件 `api_bridge.rs`）；
//! 本锁钉三件事：
//!
//! 1. **注册完备且归属显式**：每个 `#[tauri::command]` 都必须出现在
//!    `bootstrap/run.rs` 的 `generate_handler![…]`，且以真实模块路径
//!    `plugin::commands::<域>::<name>` 注册。**不得经 `commands/mod.rs` 再导出**：
//!    `pub use` 不会带出 `#[tauri::command]` 生成的 `__cmd__*` 辅助项（实测 2026-12-15
//!    编译失败），且会让「定义在 X、注册在 Y」的归属不可见；
//!    漏注册只在运行时回 "command not found"，编译器不校验；
//! 2. **身份门先于副作用**：带 `credential` 的命令体必须调用核心唯一身份门
//!    （`require_host_surface` / `authorize_plugin_call`）；授权管理命令还必须
//!    经 `AuthPolicyStore::with_ledger` 读写（不持主库句柄）；
//! 3. **核心无残留**：`wasm-core` 不得再出现 `api_bridge.rs` 或
//!    `#[tauri::command]`。

use std::path::{Path, PathBuf};

/// 命令面子目录（每域一文件；`mod.rs` 只放声明，不含命令）
const COMMAND_DIR: &str = "src/plugin/commands";

fn desktop_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(desktop_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// 命令面文件：(模块名, 源码)
fn command_files() -> Vec<(String, String)> {
    let dir = desktop_root().join(COMMAND_DIR);
    let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("read dir {COMMAND_DIR}: {e}"));
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map(|e| e == "rs").unwrap_or(false) && path.file_name() != Some("mod.rs".as_ref()) {
            let module = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_else(|| panic!("命令文件名非 UTF-8: {}", path.display()))
                .to_string();
            let src = read(&format!("{COMMAND_DIR}/{module}.rs"));
            out.push((module, src));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// `generate_handler![…]` 注册块（去注释）
fn registered_block() -> String {
    let lib = read("src/bootstrap/run.rs");
    let start = lib
        .find("generate_handler![")
        .expect("bootstrap/run.rs 必须有 generate_handler![");
    lib[start..]
        .lines()
        .filter_map(|raw| {
            let line = raw.split("//").next().unwrap_or("").trim();
            (!line.is_empty() && !line.starts_with('#')).then_some(line)
        })
        .take_while(|line| !line.contains(']'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 按 `#[tauri::command]` 切块解析命令：(模块名, 命令名, 签名, 函数体)
fn bridge_commands() -> Vec<(String, String, String, String)> {
    let mut out = Vec::new();
    for (module, full) in command_files() {
        // 只扫生产面：测试模块里的命令包装不是 invoke 面
        let body = match full.find("#[cfg(test)]") {
            Some(i) => &full[..i],
            None => &full[..],
        };
        let src = body
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut search = 0;
        while let Some(attr) = src[search..].find("#[tauri::command]") {
            let start = search + attr;
            let name_start = src[start..]
                .find("fn ")
                .map(|i| start + i + 3)
                .expect("命令属性后必须有 fn");
            let name: String = src[name_start..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let sig_end = src[name_start..]
                .find('{')
                .map(|i| name_start + i)
                .expect("命令函数必须有函数体");
            let next = src[start + 1..]
                .find("#[tauri::command]")
                .map(|i| start + 1 + i)
                .unwrap_or(src.len());
            out.push((
                module.clone(),
                name,
                src[name_start..sig_end].to_string(),
                src[sig_end..next].to_string(),
            ));
            search = next;
        }
    }
    out
}

#[test]
fn every_bridge_command_is_registered_in_the_invoke_handler() {
    let block = registered_block();
    let commands = bridge_commands();
    assert!(
        commands.len() >= 20,
        "命令面解析失败（只找到 {} 条），锁可能空转",
        commands.len()
    );
    for (module, name, _, _) in &commands {
        assert!(
            block.contains(&format!("plugin::commands::{module}::{name}")),
            "命令 {name} 必须在 generate_handler! 以真实模块路径 plugin::commands::{module}::{name} 注册（不得经 commands/mod.rs 再导出）"
        );
    }
}

#[test]
fn credential_commands_gate_before_side_effects() {
    let commands = bridge_commands();
    let mut gated = 0usize;
    for (_, name, sig, body) in &commands {
        if !sig.contains("credential") {
            continue;
        }
        gated += 1;
        let has_gate = body.contains("require_host_surface(") || body.contains("authorize_plugin_call(");
        assert!(
            has_gate,
            "命令 {name} 带 credential 但函数体未调用核心身份门（require_host_surface / authorize_plugin_call）"
        );
    }
    assert!(gated >= 15, "带凭证命令只解析到 {gated} 条，身份门扫描可能失效");
}

#[test]
fn auth_management_commands_use_core_ledger_not_raw_db() {
    let src = read("src/plugin/commands/auth.rs");
    for name in [
        "plugin_auth_overview",
        "plugin_auth_set_strategy",
        "plugin_auth_revoke",
        "plugin_auth_remove_record",
    ] {
        let start = src
            .find(&format!("fn {name}("))
            .unwrap_or_else(|| panic!("缺少授权管理命令 {name}"));
        let end = src[start..]
            .find("#[tauri::command]")
            .map(|i| start + i)
            .unwrap_or(src.len());
        let body = &src[start..end];
        assert!(
            body.contains("AuthPolicyStore::with_ledger(") && body.contains("plugin_host.storage().auth_ledger()"),
            "授权管理命令 {name} 必须经核心 AuthPolicyStore + 注入账本读写（不得持主库句柄）"
        );
        assert!(
            !body.contains("State<'_, Arc<std::sync::Mutex<crate::db::Database>>>"),
            "授权管理命令 {name} 不得接收裸主库 State"
        );
    }
}

#[test]
fn commands_mod_does_not_reexport_the_host_bridge() {
    let commands_mod = read("src/plugin/commands/mod.rs");
    // 注释里会解释「为什么不得 pub use」——只在代码行上判
    let code = commands_mod
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !code.contains("pub use"),
        "commands/mod.rs 不得 pub use 再导出命令：注册面必须直接写真实归属 plugin::commands::<域>::<name>"
    );
    let host_commands = read("src/commands.rs");
    assert!(
        !host_commands.contains("pub use crate::plugin::commands"),
        "src/commands.rs 不得再导出插件命令面：注册面必须直接写真实归属 plugin::commands::<域>::<name>"
    );
}

#[test]
fn core_has_no_command_bridge_residue() {
    let core_src = desktop_root().join("../../../wasmnest-lib/wasmnest-wasm-core/src");
    assert!(
        !core_src.join("manager/host/api_bridge.rs").exists(),
        "核心不得再有 manager/host/api_bridge.rs"
    );
    let mut violations = Vec::new();
    let mut stack = vec![core_src];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().map(|e| e == "rs").unwrap_or(false) {
                let content = std::fs::read_to_string(&path).unwrap_or_default();
                let has_command_attr = content.lines().any(|line| {
                    let line = line.trim_start();
                    line.starts_with("#[tauri::command]")
                });
                if has_command_attr {
                    violations.push(path.display().to_string());
                }
            }
        }
    }
    assert!(violations.is_empty(), "核心仍有 #[tauri::command] 残留：{violations:?}");
}

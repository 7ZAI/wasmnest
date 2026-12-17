//! 宿主侧 WIT 绑定（全 world `bindgen!`，宿主直连绑定的能力域共用一份）
//!
//! **为什么宿主要自带一份绑定**（孤儿规则）：`impl Trait for WasmPluginState`
//! 要求 trait 或类型之一本地——`WasmPluginState` 属 host-kit（对任何消费方都是
//! 外部类型），故**装配方必须自己生成 trait**。本文件是桌面 WIT 绑定的唯一落点：
//! wasm-core 内核不再 bindgen 桌面 world（它只绑 core 交集，见
//! `../wasmnest-lib/wasmnest-wasm-core/src/manager/runtime/core_binding.rs`），
//! cap 扩展 interface 的 trait 由本文件生成，各能力 crate（provider 侧）则 bindgen
//! 各自的 `wit/<domain>.wit` 分片。三方生成的 `wasmnest::<pkg>::host_*::Host`
//! **同名但不同类型**（每域一包）。
//!
//! ## 纪律（宿主直连绑定域）
//!
//! - 宿主直连绑定域（crypto / auth / task / process / app / timer / api_call /
//!   connection）的 `Host` impl 一律引用**本文件**的绑定；
//! - **不得**再实现内核或能力 crate 生成的同名 trait——同一个 interface 被两份
//!   `add_to_linker` 注册 ⇒ 装配期 `defined twice`（`wasmnest-server-http`
//!   plugin_binding 的同名 trait 警示同源）；
//! - 绑定配置与内核逐字一致（`exports: { default: async }`——宿主 async 化门禁：
//!   wasip3 async store 下同步 call 报错，统一 async 化让 wasip2/unknown 插件与
//!   wasip3 走同一条调用路径）。

use wasmtime::component::bindgen;

bindgen!({
    // 端 `wit/` 是生成物目录（同 package 拼装，push_dir 加载）
    path: "../packages/plugin-sdk-desktop/rust/wit",
    world: "plugin",
    exports: { default: async },
});

#[cfg(test)]
mod tests {
    //! 端清单（compose.json）↔ 宿主装配面静态对照锁
    //!
    //! 单一事实源口径：一份 `<end>-capabilities.json` 同时驱动 ① WIT 拼装
    //! ② 宿主白名单 ③ ABI 计数——「组合了什么」只有一个答案。本测试钉住桌面清单
    //! 的字段完整性与它声明的组合面，漂移（增删组合 / 改 ABI / 改 world）即红。
    //!
    //! 对照口径（静态版）：
    //! - caps 键 = 组合单元，分两类：
    //!   ① 能力域 crate 分片（`pty` / `mdns` / `peer` / `http` / `ws`）——对应引擎
    //!      crate 的 MODULE_NAME（pty / discovery / peer-net / http / websocket，
    //!      宿主 Cargo.toml 依赖即编译期证明），cap 真源指向 crate 的 `wit/<domain>.wit`；
    //!   ② 端扩展 / 宿主直连绑定域（`http-endpoint` / `ws-server` / `desktop`）——
    //!      真源在宿主 `wit-src/`，MODULE_INTERFACES 在宿主 `src/plugin/`。
    //! - 各端 cap 分片（一域一文件的 `world cap-<key>`）import 名集合 == 宿主直连
    //!   绑定域 MODULE_INTERFACES 的 host-* 名并集（11 个）。
    //! - 版本一致性：端清单 package 名 == 能力仓 `wasmnest-contract` crate 的
    //!   `PACKAGE_NAME`，桌面 WIT 源文件 package 行 == `package <name>@<version>;`
    //!   （`abi.version` 已退役，本判据不读它）。

    use std::path::PathBuf;

    fn manifest_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../packages/plugin-sdk-desktop/compose.json")
    }

    /// 仓根（`wasmnest-desktop/src-tauri` → `../..`）
    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// 能力仓 WIT 包版本真源（版本一致性检查的唯一出处）
    ///
    /// 真源是零依赖契约 crate 的常量文件 `wasmnest-contract/src/lib.rs`（能力仓经
    /// sibling `../wasmnest-lib` 入图；单点化：能力域 `inventory` 静态自报要求
    /// 编译期常量，JSON 真源结构性冲突）；抽取只认
    /// `pub const <NAME>: &str = "<值>";` 形态，并断言 `PACKAGE` 与前后两者自洽。
    fn package_source() -> (String, String) {
        let path = repo_root().join("../wasmnest-lib/wasmnest-contract/src/lib.rs");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("能力仓 ../wasmnest-lib/wasmnest-contract/src/lib.rs 缺失: {e}"));
        let const_of = |name: &str| -> String {
            let needle = format!("pub const {name}: &str = \"");
            let start = raw
                .find(&needle)
                .unwrap_or_else(|| panic!("{} 缺常量 {name}", path.display()))
                + needle.len();
            let rest = &raw[start..];
            let end = rest
                .find('"')
                .unwrap_or_else(|| panic!("{} 常量 {name} 未闭合", path.display()));
            rest[..end].to_string()
        };
        let name = const_of("PACKAGE_NAME");
        let version = const_of("PACKAGE_VERSION");
        assert_eq!(
            const_of("PACKAGE"),
            format!("{name}@{version}"),
            "{} 的 PACKAGE 与 NAME@VERSION 自洽（ADR 0051 D3）",
            path.display()
        );
        (name, version)
    }

    /// 读端清单里一个分片真源的 package 行（`package <name>@<x.y.z>;`）
    fn slice_package_line(path: &std::path::Path) -> String {
        std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("{} 不可读: {e}", path.display()))
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("package "))
            .unwrap_or_else(|| panic!("{} 缺 package 声明行", path.display()))
            .to_string()
    }

    /// 端清单声明的全部包（core + face → 契约包；caps → 各自 package 字段）。
    ///
    /// 返回 `(包名@版本 -> 来源描述)`；同名包版本冲突即红（拆包后同名包只能有一个版本）。
    fn declared_packages(m: &serde_json::Value) -> std::collections::BTreeMap<String, String> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let (pkg_name, pkg_version) = package_source();
        let mut out = std::collections::BTreeMap::new();
        out.insert(
            format!("{pkg_name}@{pkg_version}"),
            "wasmnest-contract（core / face）".to_string(),
        );
        for (key, spec) in m["caps"].as_object().expect("caps 是对象") {
            let rel = spec["file"].as_str().unwrap_or_else(|| panic!("caps.{key}.file 缺失"));
            let declared = spec["package"]
                .as_str()
                .unwrap_or_else(|| panic!("caps.{key}.package 缺失"));
            let line = slice_package_line(&root.join(rel));
            let full = line.trim_start_matches("package ").trim_end_matches(';').to_string();
            let name = full.rsplit_once('@').map(|(n, _)| n).unwrap_or(&full);
            assert_eq!(
                name, declared,
                "caps.{key} 声明包名 `{declared}`，但分片真源 {rel} 的 package 行是 `{full}`"
            );
            if let Some(prev) = out.insert(full.clone(), format!("caps.{key}（{rel}）")) {
                panic!("同名包只能有一个版本：{full} 同时出现在 {prev} 与 caps.{key}");
            }
        }
        out
    }

    #[test]
    fn compose_manifest_fields_are_complete() {
        let raw = std::fs::read_to_string(manifest_path()).unwrap_or_else(|e| panic!("端清单缺失: {e}"));
        let m: serde_json::Value =
            serde_json::from_str(&raw).expect("端清单 JSON 可解析（compose-wit.mjs 的消费前提）");
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");

        assert_eq!(m["world"], "plugin", "主 world 名是组合装配面");
        assert_eq!(
            m["package"], "wasmnest:plugin",
            "端清单 package 只声明包名——版本由 scripts/compose-wit.mjs 按能力仓 \
             wasmnest-contract 注入（ADR 0051 D3 单点化），清单回写版本=第二真源"
        );

        // compose v2：caps 值 = { file, package }，package 只写包名。
        let caps = m["caps"].as_object().expect("caps 是对象");
        let mut keys: Vec<&str> = caps.keys().map(|s| s.as_str()).collect();
        keys.sort();
        assert_eq!(
            keys,
            vec![
                "api-call",
                "app",
                "audio",
                "auth-center",
                "browser",
                "clipboard",
                "connection-registry",
                "crypto",
                "fs-desktop",
                "http",
                "http-endpoint",
                "mdns",
                "notify",
                "peer",
                "platform-desktop",
                "process",
                "pty",
                "task",
                "timer",
                "tunnel",
                "ws",
                "ws-server",
            ],
            "caps 键漂移：能力域十（pty/mdns/peer/http/ws/notify/clipboard/tunnel/audio/browser）+ 端扩展十二片 \
             （http-endpoint/ws-server/api-call/app/auth-center/connection-registry/crypto/ \
             fs-desktop/platform-desktop/process/task/timer）是当前唯一答案（ADR 0061 §3.2）"
        );
        for (key, spec) in caps {
            let rel = spec["file"]
                .as_str()
                .unwrap_or_else(|| panic!("caps.{key} 必须是 {{ file, package }}（compose v2 schema）"));
            assert!(root.join(rel).exists(), "caps.{key} 的 file 真源缺失: {rel}");
            let declared = spec["package"].as_str().expect("caps.*.package 是字符串");
            assert!(
                !declared.contains('@'),
                "caps.{key}.package 不得含版本（版本真源=分片 .wit 的 package 行）"
            );
        }

        for rel in [
            m["core"].as_str().expect("core 为路径"),
            m["face"].as_str().expect("face 为路径"),
        ] {
            let line = slice_package_line(&root.join(rel));
            let (pkg_name, pkg_version) = package_source();
            assert_eq!(
                line,
                format!("package {pkg_name}@{pkg_version};"),
                "{rel} 的 package 行与契约真源 wasmnest-contract/src/lib.rs 漂移——\
                 顶层文件必须同属 wasmnest:plugin 且同版本（wit-parser 要求）"
            );
        }

        let mut worlds: Vec<&str> = m["worlds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        worlds.sort();
        assert_eq!(
            worlds,
            vec!["desktop-compat", "plugin", "plugin-auth-policy", "plugin-binary",
                "plugin-system", "plugin-task", "plugin-worker", "plugin-ws"],
            "worlds 漂移：桌面 8 个 world 是合成 package 的完整面（desktop-compat = file-transfer 单产物的移动宿主桩绑定面，\
             plugin-worker = events-worker 的 SDK 绑定面，两者皆 binding-only、宿主不实例化）"
        );

        // 包表自洽（同名包不得双版本）；顺带保证每个 caps 分片都可读。
        let packages = declared_packages(&m);
        assert!(
            packages.len() == caps.len() + 1,
            "包表条数 {} != caps {} + 契约包 1（同名包被合并或缺失）",
            packages.len(),
            caps.len()
        );
    }

    /// 宿主白名单字面量的 `<pkg>@<ver>` 必须与端清单声明的包表逐字一致
    ///
    /// 拆包后宿主 `MODULE_INTERFACES` 跨多个包，接口名相同但版本不同的写法在编译面
    /// 完全合法、运行期探测恒 None。此锁是「宿主字面量 ↔ compose 声明」的对偶面。
    #[test]
    fn host_module_interface_packages_match_compose_declaration() {
        let raw = std::fs::read_to_string(manifest_path()).unwrap_or_else(|e| panic!("端清单缺失: {e}"));
        let m: serde_json::Value = serde_json::from_str(&raw).expect("端清单 JSON 可解析");
        let declared = declared_packages(&m);
        let registry = wasmnest_host_kit::ModuleRegistry::collected();
        let mut checked = 0usize;
        for desc in registry.descs() {
            for iface in desc.interfaces {
                let (package, _) = iface
                    .split_once('/')
                    .unwrap_or_else(|| panic!("接口路径应形如 ns:pkg@ver/iface，实际 {iface}"));
                assert!(
                    declared.contains_key(package),
                    "宿主模块 `{}` 声明的接口 {iface} 指向包 `{package}`，但端清单未声明该包 \
                     （能力域拆包后版本段各不相同，逐字不匹配＝运行期探测恒 None）",
                    desc.name
                );
                checked += 1;
            }
        }
        assert!(checked >= 10, "白名单接口只检查到 {checked} 条，锁可能空转");
    }

    // ==================== 组合面 / 装配面动态锁 ====================

    /// 收集 WIT 源码里的 interface 定义名（`interface <name> {`）
    fn collect_interface_defs(src: &str, out: &mut Vec<String>) {
        for line in src.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("interface ") {
                if let Some(name) = rest.split_whitespace().next() {
                    out.push(name.to_string());
                }
            }
        }
    }

    /// 提取 `world <name> { … }` 体内的 import interface 名（`import <name>;`）
    fn wit_world_imports(src: &str, world: &str) -> Vec<String> {
        let marker = format!("world {world} {{");
        let Some(pos) = src.find(&marker) else {
            return Vec::new();
        };
        let body = &src[pos + marker.len()..];
        let end = body.find('}').unwrap_or(body.len());
        body[..end]
            .lines()
            .filter_map(|l| {
                let t = l.trim();
                t.strip_prefix("import ")
                    .and_then(|rest| rest.strip_suffix(';'))
                    .map(|name| name.trim().to_string())
            })
            .collect()
    }

    /// 能力域 crate 自持分片 bindgen 锁
    ///
    /// 能力域 crate 的 provider 侧 `bindgen!` 不得指回端 SDK 生成物目录：
    /// 共享交集域的绑定源必须是**能力域自己的契约文件**（`<crate>/wit/<domain>.wit`）。
    /// WS 客户端是特例：绑定唯一落点已迁**宿主装配面**（`src/plugin/domains/ws.rs`，
    /// 指向共享契约真源 `wasmnest-ws-client-engine/wit/ws.wit`），能力域 crate
    /// 不再自报客户端 WIT 模块（D06b）。
    /// 回接形态 = path 又指回端生成物目录（`plugin-sdk-desktop/rust/wit`）或 world 用
    /// 整份 `plugin`——那是 POC 实测的第一性问题。
    ///
    /// 判据按**代码行**比对（跳注释行）：这些文件的注释正当地提到迁移史。
    #[test]
    fn capability_domains_bind_their_own_wit_slices() {
        // (crate 目录, 绑定源文件, 自持分片（可含 `..` 相对路径）, world)
        const DOMAINS: &[(&str, &str, &str, &str)] = &[
            (
                "../wasmnest-lib/wasmnest-pty-engine",
                "src/plugin_binding.rs",
                "wit/pty.wit",
                "cap-pty",
            ),
            (
                "../wasmnest-lib/wasmnest-server-http",
                "src/plugin_binding.rs",
                "wit/http.wit",
                "cap-http",
            ),
            (
                "../wasmnest-lib/wasmnest-server-peer-net",
                "src/plugin_binding.rs",
                "wit/peer.wit",
                "cap-peer",
            ),
            (
                "../wasmnest-lib/wasmnest-discovery-engine",
                "src/lib.rs",
                "wit/mdns.wit",
                "cap-mdns",
            ),
        ];
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (crate_dir, src_rel, slice_rel, world) in DOMAINS {
            let src_path = repo_root.join(crate_dir).join(src_rel);
            let source =
                std::fs::read_to_string(&src_path).unwrap_or_else(|e| panic!("不可读 {}: {e}", src_path.display()));
            // 分片真源本体在场（path 指向不存在的文件同样要红）+ world 声明在分片内
            let slice_path = repo_root.join(crate_dir).join(slice_rel);
            let slice_src = std::fs::read_to_string(&slice_path)
                .unwrap_or_else(|e| panic!("自持分片缺失 {}: {e}", slice_path.display()));
            assert!(
                slice_src
                    .lines()
                    .any(|l| l.trim_start().starts_with(&format!("world {world}"))),
                "{crate_dir}/{slice_rel} 未声明 `world {world}`（path/world 至少一侧指错）"
            );

            let code_lines: Vec<&str> = source.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
            assert!(
                code_lines.iter().any(|l| l.contains(&format!("path: \"{slice_rel}\""))),
                "{crate_dir}/{src_rel} 的 bindgen 未指向自持分片 `path: \"{slice_rel}\"`\
                 （票 05 终态：能力域不得再绑端 WIT）"
            );
            assert!(
                code_lines.iter().any(|l| l.contains(&format!("world: \"{world}\""))),
                "{crate_dir}/{src_rel} 的 bindgen 未声明 `world: \"{world}\"`"
            );
            for banned in ["plugin-sdk-desktop", "plugin-sdk-mobile"] {
                if let Some(hit) = code_lines.iter().find(|l| l.contains(banned)) {
                    panic!(
                        "{crate_dir}/{src_rel} 代码行出现端 SDK WIT 引用 `{banned}`（行：{hit}）——\
                         能力域在契约面绑死端（票 01 POC 第一性问题），回接即移动侧无法复用本 crate"
                    );
                }
            }
        }

        // D06b：WS 客户端绑定唯一落点是宿主装配面，能力域不再自报客户端 WIT 模块
        let host_ws_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/plugin/domains/ws.rs");
        let host_ws_src =
            std::fs::read_to_string(&host_ws_path).unwrap_or_else(|e| panic!("不可读 {}: {e}", host_ws_path.display()));
        let host_ws_code: Vec<&str> = host_ws_src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect();
        for needle in [
            "path: \"../../../wasmnest-lib/wasmnest-ws-client-engine/wit/ws.wit\"",
            "world: \"cap-ws\"",
        ] {
            assert!(
                host_ws_code.iter().any(|l| l.contains(needle)),
                "桌面客户端 WIT 绑定未指向共享契约真源（缺 `{needle}`）"
            );
        }
        let ws_binding_path = repo_root.join("../wasmnest-lib/wasmnest-server-websocket/src/plugin_binding.rs");
        let ws_binding_src = std::fs::read_to_string(&ws_binding_path)
            .unwrap_or_else(|e| panic!("不可读 {}: {e}", ws_binding_path.display()));
        assert!(
            !ws_binding_src
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .any(|l| l.contains("bindgen!")),
            "server-websocket 不得再自报客户端 WIT 绑定（已迁宿主装配面）"
        );
    }

    /// 端清单 ↔ 宿主装配面**动态**对照锁（静态版的加深）
    ///
    /// 静态版（`compose_manifest_fields_are_complete` /
    /// `host_module_interface_packages_match_compose_declaration`）钉住 caps 键集与真源在场；
    /// 本锁把它推到语义面——用两侧共有的词汇（interface 路径）做双向覆盖，即
    /// 「清单域名集 == 白名单能力域模块集」的可执行形态：
    ///
    /// ① 正向（cap world import → 模块）：每个 cap 世界 import 的 interface 都必须有
    ///    白名单模块认领（组合进了插件 import 集却没人装配 ⇒ 实例化即炸）；
    /// ② 反向（模块 interface → 合成 package）：每个白名单模块声明的每个 interface
    ///    都必须在 core.wit 或某一 cap 真源里有定义（装配面与组合面脱节 ⇒ 红）。
    ///
    /// 覆盖端 = 桌面（白名单机制在宿主侧；移动端无 host-kit 注册表，对照面在
    /// 移动 compose.json 与移动 WIT 生成物的等价性，由漂移锁 + 移动宿主测试各自兜住）。
    #[test]
    fn compose_caps_and_host_module_interfaces_cover_each_other() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        // ① 装配面：白名单模块 → interface 名（`wasmnest:<pkg>@<ver>/host-x` → `host-x`，
        //    rsplit('/') 剥版本后缀——版本化契约下天然免疫，与 WIT world import 的
        //    纯接口名两侧对得上）
        let registry = wasmnest_host_kit::ModuleRegistry::collected();
        let descs = registry.descs();
        assert!(
            descs.len() >= 10,
            "能力模块收集面过小（{} 个），锁可能空转（能力 crate 未链接 / 编译面缺 common-host）",
            descs.len()
        );
        let mut module_ifaces: Vec<(String, String)> = Vec::new();
        for d in &descs {
            for iface in d.interfaces {
                module_ifaces.push((
                    iface.rsplit('/').next().unwrap_or(iface).to_string(),
                    d.name.to_string(),
                ));
            }
        }
        // ② 组合面：caps 真源 + core.wit
        let raw = std::fs::read_to_string(manifest_path()).unwrap_or_else(|e| panic!("端清单缺失: {e}"));
        let m: serde_json::Value = serde_json::from_str(&raw).expect("端清单 JSON 可解析");
        let caps = m["caps"].as_object().expect("caps 是对象");
        let mut cap_worlds: Vec<(String, String)> = Vec::new(); // (cap key, 真源内容)
        for (key, v) in caps {
            let path = repo_root.join(v["file"].as_str().expect("caps.*.file 是路径"));
            let src =
                std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cap 真源不可读 {}: {e}", path.display()));
            cap_worlds.push((key.clone(), src));
        }
        let mut defined: Vec<String> = Vec::new();
        {
            let core_path = repo_root.join(m["core"].as_str().expect("core 为路径"));
            let core_src = std::fs::read_to_string(&core_path)
                .unwrap_or_else(|e| panic!("core.wit 不可读 {}: {e}", core_path.display()));
            collect_interface_defs(&core_src, &mut defined);
        }
        for (_, src) in &cap_worlds {
            collect_interface_defs(src, &mut defined);
        }
        // ① 正向：cap 世界组合的 interface 必须有人装配
        for (key, src) in &cap_worlds {
            let world = format!("cap-{key}");
            let imports = wit_world_imports(src, &world);
            assert!(
                !imports.is_empty(),
                "cap `{key}` 的 `world {world}` 无 import（判据会空转：真源文件或 world 名写错？）"
            );
            for iface in &imports {
                let owners: Vec<&str> = module_ifaces
                    .iter()
                    .filter(|(n, _)| n == iface)
                    .map(|(_, module)| module.as_str())
                    .collect();
                assert!(
                    !owners.is_empty(),
                    "cap `{key}` 组合了 interface `{iface}`，但没有任何白名单模块认领它——\
                     组合面与装配面脱节（补能力模块自报 + expect_host_module!，或从 caps 摘除）"
                );
            }
        }
        // ② 反向：装配的 interface 必须在合成 package 里有定义
        for (iface, module) in &module_ifaces {
            assert!(
                defined.contains(iface),
                "白名单模块 `{module}` 声明 interface `{iface}`，但它不在合成 package\
                 （core.wit ∪ caps）里定义——装配面与组合面脱节"
            );
        }
    }
}

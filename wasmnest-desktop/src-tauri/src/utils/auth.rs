//! 宿主认证面：认证中心裁决后的连接身份 + 桥接门（**不含任何设备凭证材料**）
//! - [`identity`]：认证中心裁决后交给宿主的连接身份（字段集被结构锁钉死）
//! - [`auth_center`]：桥接门（问中心一次 + `deny_kind` 三态分类 + 组合式零解析转发）
//!
//! `jwt`（宿主自持 HS256 签发/验签）与 `host_secrets`（宿主属主密钥托管）已整模块
//! 退役——入场密钥的真源在认证中心（`com.wasmnest.auth-center`）；
//! `biometric`（生物凭证验签/挑战管理）已随 B-downsink（2026-09-30）退役——生物
//! 公钥托管与验签执行下沉认证中心私有库（`auth_records::biometric_key_*` + WASM 内
//! p256）。宿主认证面只剩「问中心」这一个方向。
//!
//! `auth_center` 裁决面/桥接门留在本模块（auth 桥接是宿主薄壳）；注册表真源仍在
//! wasm-core 的 `host_api::auth_center`（WIT 绑定面），本模块单向依赖取用。
//!
//! host-auth 域（含 `test_seed_plugin_secret` 种子函数）迁宿主 `src/plugin/domains/auth.rs`
//! 后，`test_tokens` 测试夹具随依赖**迁回本模块**。消费方 = lib 集成测试
//!（session_e2e / system_component_test / auth_center_perf）。

pub mod auth_center;
pub mod identity;
pub mod test_tokens;

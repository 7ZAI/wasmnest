//! 能力域宿主接线（每域一文件，端口 adapter / WIT impl 与装配自报同处）
//!
//! 两种形态（详见 `plugin.rs` 头注释）：
//! - **端口 adapter**：audio / browser / http / mdns / peer / pty / tunnel / ws——
//!   域机制在能力 crate，本层补权限门、装配自报与白名单条目；
//! - **直连 WIT impl**：api_call / app / auth / clipboard / connection / crypto / fs /
//!   notify / platform / process / task / timer——无独立能力 crate，装配方自生成
//!   bindgen（孤儿规则），域函数与 WIT impl 同处。

pub mod api_call;
pub mod app;
pub mod audio;
pub mod auth;
pub mod browser;
pub mod clipboard;
pub mod connection;
pub mod crypto;
pub mod fs;
pub mod http;
pub mod mdns;
pub mod notify;
pub mod peer;
pub mod platform;
pub mod process;
pub mod pty;
pub mod task;
pub mod timer;
pub mod tunnel;
pub mod ws;

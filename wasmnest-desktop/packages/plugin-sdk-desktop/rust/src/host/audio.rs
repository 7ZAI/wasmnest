//! 宿主能力：插件私有音频采集（WIT `host-audio`，v1）
//!
//! 裸 PCM 采集引擎原语：枚举输入设备、打开采集流、按游标拉取交错 S16LE、
//! 读取电平快照。**不包含** VAD / 分段 / 编码 / 降噪 / 回放 / 设备热插拔事件
//! ——语音识别与分段策略归插件，本 trait 只搬运标准 PCM。
//!
//! # 权限两域（可独立授予 / 审计）
//!
//! - `audio:capture`：`audio_open` / `audio_start` / `audio_stop` /
//!   `audio_close`（占用麦克风的高风险面）；
//! - `audio:io`：`audio_list_devices` / `audio_status` / `audio_ring_fetch` /
//!   `audio_level`（数据面）。
//!
//! # 帧环游标
//!
//! 首次 `from_offset = 0`，此后一律传上次返回的 `next_offset`（续拉不重复）；
//! `truncated = true` 表示游标落后于环驻留起点，中间字节已被淘汰——调用方必须
//! 按 resync 语义重建上下文。`level` 尚无完整窗口时返回 `Ok(None)`，不是错误。

use super::HostError;

/// 一台输入设备的元数据（WIT `device-info`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    /// 后端内不透明设备标识（传给 [`HostAudio::audio_open`] 的 `deviceId`）
    pub id: String,
    /// 人类可读设备名
    pub name: String,
    /// 是否系统当前默认输入设备
    pub is_default: bool,
    /// 该设备支持的最大输入声道数
    pub max_input_channels: u32,
    /// 该设备支持的采样率（Hz，去重升序）
    pub sample_rates: Vec<u32>,
}

/// 一次帧环拉取的返回（WIT `ring-fetch-result`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioRingFetch {
    /// `[实际起点, next_offset)` 区间的 PCM 字节（交错 S16LE，未解码）
    pub data: Vec<u8>,
    /// 下一次拉取应传的游标
    pub next_offset: u64,
    /// 传入游标落后于环驻留起点（有字节被淘汰）→ 需 resync
    pub truncated: bool,
}

/// 电平快照（WIT `level-snapshot`）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioLevelSnapshot {
    /// 均方根幅度，0.0..=1.0
    pub rms: f32,
    /// 窗口内峰值幅度，0.0..=1.0
    pub peak: f32,
    /// 该窗口覆盖的样本数（每声道计数）
    pub window_samples: u32,
}

/// 音频采集能力 trait —— 函数签名与 WIT `host-audio` 一一对应
pub trait HostAudio {
    /// 枚举可用输入设备（`audio:io`）；无设备是 `Ok(vec![])`，不是错误
    fn audio_list_devices(&self) -> Result<Vec<AudioDeviceInfo>, HostError>;

    /// 流状态快照 JSON（`audio:io`，camelCase；`state` 为
    /// idle / running / stopped / terminated）
    fn audio_status(&self, stream_id: &str) -> Result<String, HostError>;

    /// 打开一条采集流（`audio:capture`）；打开不开始采集（须再 `audio_start`）
    fn audio_open(&self, config_json: &str) -> Result<String, HostError>;

    /// 开始采集（`audio:capture`）；已在采集中返回错误
    fn audio_start(&self, stream_id: &str) -> Result<(), HostError>;

    /// 停止采集（`audio:capture`，保留句柄与帧环历史）
    fn audio_stop(&self, stream_id: &str) -> Result<(), HostError>;

    /// 停止并销毁（`audio:capture`，摘注册表 + 释放帧环）
    fn audio_close(&self, stream_id: &str) -> Result<(), HostError>;

    /// 按游标拉取帧环 PCM（`audio:io`）
    fn audio_ring_fetch(
        &self,
        stream_id: &str,
        from_offset: u64,
        max_bytes: u32,
    ) -> Result<AudioRingFetch, HostError>;

    /// 最近一个完整电平窗口（`audio:io`）；尚无完整窗口 = `Ok(None)`
    fn audio_level(&self, stream_id: &str) -> Result<Option<AudioLevelSnapshot>, HostError>;
}

//! 宿主能力：内嵌 worker 调度域（host-worker）
//!
//! worker = 插件内嵌的**即用即弃纯计算 wasm 子资源**：主插件把重计算（符号解析、
//! 大文件扫描、压缩……）提交给宿主，宿主用**一线程一实例、用完即弃**的方式在
//! 独立 Store 里跑，线性内存在终态事件投递之前就已释放。主插件实例因此不被重计算
//! 占住——主插件单实例串行，一次长计算会卡住它全部命令。
//!
//! 与 host-task 的分工：host-task 让宿主**并发执行既有宿主原语**（读文件、跑进程、
//! 发 HTTP），编排判断仍归插件；host-worker 让宿主**执行插件自己的 wasm 代码**，
//! 零宿主 import（仅 WASI），失败是 job 级的——guest trap / 燃料耗尽 / 内存超限 /
//! 栈溢出 / 产物违规只废那一个 job，主插件与后续 job 不受影响。
//!
//! worker 本体是**声明插件的私属子资源**：manifest `workers` 块 + 插件包 `worker/`
//! 目录；宿主在插件激活时登记声明、停用时撤销。声明生命周期之外提交的 job 会被
//! 同步拒绝。
//!
//! 权限：`worker:run`（与 `task:run` 同款判据——并发能力与数据访问能力解耦授权；
//! worker 零宿主 import，故没有第二道域权限门）。submit / cancel 同门。
//!
//! **重入纪律（红线）**：终态经可选导出 `events-worker#on-worker-event`
//! （[`WasmPlugin::on_worker_event`](crate::wasm::WasmPlugin::on_worker_event)）投递，
//! 与所有宿主→插件导出调用共用同一把实例锁。插件**禁止**在 guest 调用栈内同步
//! 等待自己 job 的终态——worker 不提供宿主侧 join 原语，等待只会把事件投递排在
//! 本次调用之后，直到燃料耗尽 trap。终态消费只能在事件回调 / 后续空闲调用里做。
//!
//! 事件直载输出、宿主不缓存（没有可回查的快照），故宿主侧回调队列满载是
//! **背压阻塞**（完成线程等待，消费即放行）而非丢弃——丢弃即结果永久丢失。

use super::HostError;

/// 内嵌 worker 调度域（host-worker）—— 签名与 WIT `host-worker` 一一对应
pub trait HostWorker {
    /// 受理一个 worker job（1 submit = 1 run；fan-out = 连发 N 个 submit）。
    ///
    /// **同步校验失败即 `Err`**（不排队、不重试）：worker 名未在 manifest `workers`
    /// 块声明 / 输入超限（按 JSON 转义后的字节数计，上限 1 MiB）/ 本插件在途 job 数
    /// 已达上限。受理成功**立即**返回 job id——不阻塞 Store。
    ///
    /// 运行期失败（实例化 / guest trap / 燃料耗尽 / 内存超限 / 栈溢出）**不在此处
    /// 返回**，一律归入终态事件的 `failed`（见 [`HostWorker::submit`] 的对偶回调
    /// [`WasmPlugin::on_worker_event`](crate::wasm::WasmPlugin::on_worker_event)）。
    ///
    /// `input` / 输出均为 JSON 字符串（WIT `string` 承载 UTF-8 JSON）；输出上限
    /// 1 MiB，超限的 job 归入 `failed`。
    fn submit(&self, worker: &str, input: &str) -> Result<String, HostError>;

    /// 标记取消（**非强杀**，幂等）：排队中的 job 立即进入 `canceled`；运行中的 job
    /// 跑完后进入 `canceled` 且**不带输出**。不抢占——燃料自然终结。
    fn cancel(&self, job_id: &str) -> Result<(), HostError>;
}

/**
 * 前端日志框架（基于 loglevel）——替代原生 console.* 的统一日志入口
 *
 * 为什么用 loglevel 而非裸 console：
 * - 统一 level 语义（trace/debug/info/warn/error），与后端 tracing 对齐
 * - methodFactory 官方扩展点：日志输出可整体接管（转发落盘 / 生产剥离），
 *   无需逐处 console 嫁接
 * - 生产构建零开销：空函数实现，日志"相当于不存在"
 *
 * 行为契约（双端一致，与旧 devConsoleRelay 等价）：
 * - dev（import.meta.env.DEV）：先调原始 console（DevTools 照常可见），
 *   再批量转发到 Rust `report_frontend_log`（target=frontend 落盘）
 * - release：info/debug 空函数；**error/warn 仍批量转发落盘**（ADR 0030：技术详情
 *   只进日志，前端 release 侧同样成立——此前 release 为空函数，前端侧详情不落盘）
 * - 转发失败静默（仅一次警告），防止递归输出
 *
 * 初始化：main.ts 调用 `initFrontendLogger()`（默认读 import.meta.env.DEV）；
 * 测试可显式 `configureLogger(true/false)` 控制 dev/release 分支。
 */

import loglevel from 'loglevel'
import { invoke } from '@/utils/invoke'

/** 转发给后端的单条日志记录（level 后端已归一化，见 Rust normalized_level） */
export interface FrontendLogEntry {
  level: string
  message: string
}

/** 攒批条数阈值，达到后立即发送 */
export const FLUSH_THRESHOLD = 50
/** 定时发送间隔（毫秒），保证低频日志也能及时落盘 */
export const FLUSH_INTERVAL_MS = 400

/**
 * 单条日志参数序列化后的长度上限（字符）。
 *
 * release 下 `error/warn` 会攒批经 IPC 落盘；`logger.error(..., e)` 传的多是
 * Tauri 错误信封（含 params），若不截断，大对象会被同步 `JSON.stringify` 卡住
 * 主线程并整包发进日志。截断后仍保留前缀特征，排障够用。
 */
const MAX_ARG_CHARS = 4096

/** 超长截断（保留前缀 + 省略标记，避免 JSON 结构看起来被写坏） */
function truncate(text: string): string {
  return text.length > MAX_ARG_CHARS ? `${text.slice(0, MAX_ARG_CHARS)}…[truncated]` : text
}

/** 将单个日志参数序列化为文本：Error 取 stack，对象尝试 JSON，其余 String 化 */
function stringifyArg(arg: unknown): string {
  if (arg instanceof Error) {
    // stack 比 message 信息全（含调用栈），AI agent 排查更有效
    return truncate(arg.stack || arg.message)
  }
  if (typeof arg === 'object' && arg !== null) {
    try {
      const json = JSON.stringify(arg)
      return truncate(json ?? String(arg))
    } catch {
      // 循环引用等无法直接 JSON 化：用 visited-set replacer 保留字段可读性
      const seen = new WeakSet<object>()
      try {
        const json = JSON.stringify(arg, (_key, value) => {
          if (typeof value === 'object' && value !== null) {
            if (seen.has(value)) return '[Circular]'
            seen.add(value)
          }
          return value
        })
        return truncate(json ?? String(arg))
      } catch {
        return truncate(String(arg))
      }
    }
  }
  if (arg === undefined) return 'undefined'
  return truncate(String(arg))
}

/** 将多参数拼接为单条文本（落盘后可直接 grep）；整体再封顶一次，防参数堆积 */
export function formatLogArgs(args: unknown[]): string {
  const joined = args.map(stringifyArg).join(' ')
  return joined.length > MAX_ARG_CHARS * 4 ? `${joined.slice(0, MAX_ARG_CHARS * 4)}…[truncated]` : joined
}

/** 批量转发状态（仅 dev 建立，release 不触碰） */
let entries: FrontendLogEntry[] = []
let flushTimer: ReturnType<typeof setInterval> | null = null
let reportedFailure = false

/**
 * 定时 flush 只在有积压时运行
 *
 * 此前每个日志方法的 methodFactory 在**模块加载**时就建一个 400ms interval（空队列
 * flush 直接 return），release 零日志时仍 2.5 次/s 唤醒，妨碍 WebView 长空闲（F14）。
 * 现在首条入队才起、队列排空即停。
 */
function ensureFlushTimer(): void {
  if (flushTimer) return
  flushTimer = setInterval(flush, FLUSH_INTERVAL_MS)
}

function stopFlushTimer(): void {
  if (!flushTimer) return
  clearInterval(flushTimer)
  flushTimer = null
}

/** 发送攒批日志到 Rust（失败静默，仅 warn 一次，避免转发本身引发递归日志） */
function flush() {
  if (entries.length === 0) {
    // 定时器空转一帧就收掉（阈值 flush 后的残留 interval 也在这里清）
    stopFlushTimer()
    return
  }
  const batch = entries
  entries = []
  stopFlushTimer()
  invoke('report_frontend_log', { logs: batch }).catch(() => {
    if (!reportedFailure) {
      // 动态读取当前 console.warn：测试 spy 可捕获；reportedFailure 已保证只警告一次，
      // 且警告本身经 console.warn 直调（非 logger）不会再次触发转发递归
      reportedFailure = true
      console.warn('[frontendLogger] 日志转发失败（URL 不可达；error/warn 级可能未落盘）')
    }
  })
}

/** 语义映射：loglevel 方法 → 后端级别（loglevel 的 log 即 debug 别名） */
const LEVEL_MAP: Record<string, string> = {
  trace: 'debug',
  debug: 'debug',
  log: 'debug',
  info: 'info',
  warn: 'warn',
  error: 'error',
}

/**
 * 构造 methodFactory（loglevel 调用：methodName, logLevel, loggerName）
 * @param dev 是否 dev 构建：true=原始 console + 转发落盘；false=仅 error/warn 转发落盘（
 *   info/debug 裁剪，不写 console——生产零面向用户的控制台输出，但错误详情仍落盘）
 */
function makeMethodFactory(dev: boolean) {
  return (
    methodName: string,
    _logLevel: loglevel.LogLevelNumbers,
    _loggerName: string | symbol,
  ): ((...args: unknown[]) => void) => {
    if (!dev && methodName !== 'error' && methodName !== 'warn') {
      // 生产：info/debug 空函数（零开销零输出）
      return () => {}
    }

    // 动态读取当前 console 方法（非模块级快照）：测试 spy 替换 console 后可被捕获；
    // release 下 error/warn 不写 console（仅转发落盘），original 不参与
    // SAFETY: console 的方法属性是运行时字符串索引，但 TS 的 Console 类型没有 index
    // signature；经 unknown 中转索引后回调类型断言，取值以实际运行时对象为准。
    const original = (console as unknown as Record<string, unknown>)[methodName] as
      | ((...args: unknown[]) => void)
      | undefined
    const fn = original ?? console.log
    const level = LEVEL_MAP[methodName] ?? 'debug'

    // 定时器不在方法创建时启动：首次入队才起（见 ensureFlushTimer）
    return (...args: unknown[]): void => {
      if (dev) fn.apply(console, args)
      const message = formatLogArgs(args)
      if (!message) return
      entries.push({ level, message })
      if (entries.length >= FLUSH_THRESHOLD) flush()
      else ensureFlushTimer()
    }
  }
}

const logger = loglevel.getLogger('wasmnest')

/**
 * 配置 logger（dev 全量转发 / release 仅 error-warn 转发），幂等可重入。
 * @param dev 是否 dev 构建；默认读 import.meta.env.DEV（测试可注入）
 */
export function configureLogger(dev: boolean = import.meta.env.DEV): void {
  logger.methodFactory = makeMethodFactory(dev)
  // 重建 logger 内部方法（methodFactory 变更后需调用）
  logger.setLevel(loglevel.levels.DEBUG)
}

/** main.ts 初始化入口：默认按当前构建配置 */
export function initFrontendLogger(): void {
  configureLogger(import.meta.env.DEV)
}

/** 供测试：重置转发状态（flush 定时器、失败标记、攒批） */
export function resetLoggerState(): void {
  if (flushTimer) {
    clearInterval(flushTimer)
    flushTimer = null
  }
  entries = []
  reportedFailure = false
}

// 模块加载即按构建配置初始化（业务代码 import 后即可用）
configureLogger()

export { logger }
export default logger
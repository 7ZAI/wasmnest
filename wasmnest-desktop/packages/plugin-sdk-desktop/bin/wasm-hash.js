/**
 * wasm-hash — 桌面插件产物 WASM 内容摘要的生产者（审计票 14）
 *
 * 口径（用户裁决：只写产物）：源 `plugin.json` **不带** `wasmHash`、构建也不改写源文件；
 * 摘要在产物组装完成后由产物目录内的 `<rustLibrary>.wasm` 现算，写进**产物** `plugin.json`。
 * 因此「源 manifest ≡ 产物 manifest」这条既有口径收窄为「除注入的 `wasmHash` 外一致」，
 * 构建后 `git status` 仍然干净（产物目录本身被 .gitignore 忽略）。
 *
 * 与宿主校验端同源（`src-tauri/src/plugin/manager/downloader.rs`）：同一个文件
 * （`<rust_library>.wasm`）、同一算法（SHA-256）、同一形态（小写 64 位十六进制，宿主比对
 * 时忽略大小写）。两侧各有一条同一字节向量的已知答案测试把这份对齐钉住，改任一端即转红。
 *
 * 内嵌 worker 走同一口径的第二个文件：产物 `worker/<file>`（清单 `workers[].file`），
 * 摘要写进同一条目的 `wasmHash`，装载期校验落点与主 wasm 相同（安装入口比对字节、
 * 装载入口只保文件存在性）。
 */

import { createHash } from 'node:crypto'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

/** 宿主 manifest 字段 `wasm_hash` 的形态：小写 64 位十六进制 */
export const WASM_HASH_PATTERN = /^[0-9a-f]{64}$/

/** 产物目录内的清单文件名（与宿主 PLUGIN_MANIFEST_FILE 同值） */
export const ARTIFACT_MANIFEST_FILE = 'plugin.json'

/** 清单里 wasm 文件名的推导规则（与宿主 `{rust_library}.wasm` 同形） */
export function wasmFileName(manifest) {
  const lib = typeof manifest?.rustLibrary === 'string' ? manifest.rustLibrary.trim() : ''
  return lib ? `${lib}.wasm` : null
}

/** 内嵌 worker wasm 的产物内相对目录（与宿主 `plugin_dir.join("worker").join(file)` 同形） */
export const WORKER_DIR = 'worker'

/**
 * worker wasm 的产物内绝对路径。
 *
 * `file` 只允许单一文件名——宿主加载期按同一判据拒绝路径形状（分隔符 / 盘符 / `..`），
 * 此处提前判死是为了不让「声明里带路径」走到读盘那一步（那一步会读到插件包外的字节）。
 */
export function workerWasmPath(artifactDir, file) {
  if (
    typeof file !== 'string' ||
    file.trim() === '' ||
    file.includes('/') ||
    file.includes('\\') ||
    file.includes(':') ||
    file === '.' ||
    file === '..'
  ) {
    throw new Error(
      `workers[] file 不是单一文件名: ${JSON.stringify(file)} —— worker wasm 固定在产物 ${WORKER_DIR}/ 目录下，` +
        'file 只写文件名、不含路径分隔符 / 盘符 / ".."',
    )
  }
  return join(artifactDir, WORKER_DIR, file)
}

export function sha256Hex(data) {
  return createHash('sha256').update(data).digest('hex')
}

/**
 * 把 WASM 摘要注入产物 manifest（主 wasm + 全部 `workers[]` 条目）。
 *
 * @param {string} artifactDir 产物目录（含 plugin.json 与 wasm；worker wasm 在其 `worker/` 子目录）
 * @param {{log?: (msg: string) => void}} [opts] log 缺省静默（供打包链在校验前后复用本函数）
 * @returns {{injected: boolean, wasmFile: string | null, hash: string | null, reason: string}}
 * @throws 产物清单缺失/非法 JSON，或声明了 rustLibrary / workers[] 却找不到对应 wasm 文件（fail-visible）
 */
export function injectWasmHash(artifactDir, { log = () => {} } = {}) {
  const manifestPath = join(artifactDir, ARTIFACT_MANIFEST_FILE)
  if (!existsSync(manifestPath)) {
    throw new Error(`产物目录缺少 ${ARTIFACT_MANIFEST_FILE}: ${manifestPath}`)
  }
  let manifest
  try {
    manifest = JSON.parse(readFileSync(manifestPath, 'utf-8'))
  } catch (e) {
    throw new Error(`产物 ${ARTIFACT_MANIFEST_FILE} 不是合法 JSON（${manifestPath}）: ${e.message}`)
  }

  let dirty = false
  let main = { injected: false, wasmFile: null, hash: null, reason: 'no-rust-library' }

  const file = wasmFileName(manifest)
  if (!file) {
    log('无 rustLibrary 声明（纯前端插件），跳过 WASM 摘要注入')
  } else {
    const wasmPath = join(artifactDir, file)
    if (!existsSync(wasmPath)) {
      throw new Error(
        `manifest 声明 rustLibrary=${manifest.rustLibrary} 但产物缺少 ${file}（${artifactDir}）——` +
          '宿主安装端同样会因缺文件拒装，请在构建脚本里先复制 wasm 再注入摘要',
      )
    }
    const hash = sha256Hex(readFileSync(wasmPath))
    if (manifest.wasmHash === hash) {
      log(`wasmHash 已是最新（${file} → ${hash.slice(0, 12)}…）`)
      main = { injected: true, wasmFile: file, hash, reason: 'unchanged' }
    } else {
      manifest.wasmHash = hash
      dirty = true
      log(`已注入 wasmHash（${file} → ${hash}）`)
      main = { injected: true, wasmFile: file, hash, reason: 'written' }
    }
  }

  // workers[]：逐条按 `worker/<file>` 现算并回填。与主 wasm 同一口径（只写产物、不改源清单），
  // 缺文件即抛——宿主装载入口同样会因 `worker/` 下找不到文件而拒载。
  for (const [index, entry] of (Array.isArray(manifest.workers) ? manifest.workers : []).entries()) {
    if (!entry || typeof entry !== 'object' || Array.isArray(entry)) {
      throw new Error(`产物 workers[${index}] 条目形态非法（须为对象）: ${JSON.stringify(entry)}`)
    }
    const workerPath = workerWasmPath(artifactDir, entry.file)
    if (!existsSync(workerPath)) {
      throw new Error(
        `manifest 声明 workers[${entry.name ?? index}] file=${JSON.stringify(entry.file)} 但产物缺少 ${WORKER_DIR}/${entry.file}（${artifactDir}）——` +
          '宿主装载入口同样会因缺文件拒载，请在构建脚本里先落 worker wasm 再注入摘要',
      )
    }
    const hash = sha256Hex(readFileSync(workerPath))
    if (entry.wasmHash === hash) {
      log(`workers[${entry.name ?? index}] wasmHash 已是最新（${WORKER_DIR}/${entry.file} → ${hash.slice(0, 12)}…）`)
    } else {
      entry.wasmHash = hash
      dirty = true
      log(`已注入 workers[${entry.name ?? index}] wasmHash（${WORKER_DIR}/${entry.file} → ${hash}）`)
    }
  }

  if (dirty) {
    writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`, 'utf-8')
  }
  // 没有任何写入时沿用主 wasm 的 reason（'unchanged' / 'no-rust-library'），
  // 让「注入端随即 no-op」这条既有判据在带 workers 的清单上同样成立。
  return { ...main, reason: dirty ? 'written' : main.reason }
}

/**
 * 校验产物 manifest 的 wasmHash 与实际字节一致（分发链用：构建被绕过、产物被手工替换都要转红）。
 *
 * 覆盖主 wasm 与全部 `workers[]` 条目。worker 的 `wasmHash` 与主 wasm 同判据——
 * 缺失即红：注入端总会回填，缺了只可能是构建链被绕过或产物被手工改过。
 *
 * @param {string} artifactDir 产物目录
 * @returns {{ok: true, hash: string | null} | {ok: false, error: string}}
 */
export function verifyWasmHash(artifactDir) {
  let manifest
  try {
    manifest = JSON.parse(readFileSync(join(artifactDir, ARTIFACT_MANIFEST_FILE), 'utf-8'))
  } catch (e) {
    return { ok: false, error: `产物清单不可读（${artifactDir}）: ${e.message}` }
  }

  let mainHash = null
  const file = wasmFileName(manifest)
  if (file) {
    const declared = typeof manifest.wasmHash === 'string' ? manifest.wasmHash.trim() : ''
    if (!declared) {
      return {
        ok: false,
        error: `产物缺少 wasmHash（${artifactDir}）—— 重新构建插件（node scripts/build.js）以注入摘要`,
      }
    }
    if (!WASM_HASH_PATTERN.test(declared)) {
      return {
        ok: false,
        error: `wasmHash 形态非法（须为小写 64 位十六进制）: ${JSON.stringify(declared)}（${artifactDir}）`,
      }
    }

    const wasmPath = join(artifactDir, file)
    if (!existsSync(wasmPath)) return { ok: false, error: `产物缺少 ${file}（${artifactDir}）` }

    const actual = sha256Hex(readFileSync(wasmPath))
    if (actual !== declared) {
      return {
        ok: false,
        error:
          `产物 wasmHash 与实际字节不符（${file}）: manifest=${declared} actual=${actual}` +
          ' —— 产物被替换过或构建后未重出清单，请重新构建',
      }
    }
    mainHash = actual
  }

  for (const [index, entry] of (Array.isArray(manifest.workers) ? manifest.workers : []).entries()) {
    const label = `workers[${entry?.name ?? index}]`
    if (!entry || typeof entry !== 'object' || Array.isArray(entry)) {
      return { ok: false, error: `产物 ${label} 条目形态非法（须为对象）: ${JSON.stringify(entry)}` }
    }
    let workerPath
    try {
      workerPath = workerWasmPath(artifactDir, entry.file)
    } catch (e) {
      return { ok: false, error: `${label}: ${e.message}` }
    }
    const declared = typeof entry.wasmHash === 'string' ? entry.wasmHash.trim() : ''
    if (!declared) {
      return {
        ok: false,
        error: `产物 ${label} 缺少 wasmHash（${artifactDir}）—— 重新构建插件以注入 worker 摘要`,
      }
    }
    if (!WASM_HASH_PATTERN.test(declared)) {
      return {
        ok: false,
        error: `${label} wasmHash 形态非法（须为小写 64 位十六进制）: ${JSON.stringify(declared)}`,
      }
    }
    if (!existsSync(workerPath)) {
      return { ok: false, error: `产物缺少 ${WORKER_DIR}/${entry.file}（${artifactDir}）` }
    }
    const actual = sha256Hex(readFileSync(workerPath))
    if (actual !== declared) {
      return {
        ok: false,
        error:
          `产物 ${label} wasmHash 与实际字节不符（${WORKER_DIR}/${entry.file}）: manifest=${declared} actual=${actual}` +
          ' —— 产物被替换过或构建后未重出清单，请重新构建',
      }
    }
  }

  return { ok: true, hash: mainHash }
}

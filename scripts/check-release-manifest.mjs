#!/usr/bin/env node
/**
 * release-manifest.json 一致性校验（三仓拆分 spec §6 / 票 06 / 宿主运行时票据 P2）
 *
 * 谁写：平台仓发布流程；谁读：Seam 1 装配校验、各仓 release workflow、
 * 本脚本。manifest 是跨仓版本的唯一表达——本脚本把它钉到三仓实际内容上。
 *
 * 判据（任一失败即 exit 1，错误逐条打印，不静默降级）：
 *  1. schema：product / repos.lib.tag / repos.apps.tag / contract{package,version,witSha256} / apps
 *     product 与平台仓根 `package.json` 版本一致；
 *  2. `repos.lib.tag` == 能力仓（兄弟目录 `../wasmnest-lib`，或 `WASMNEST_LIB_ROOT`）HEAD
 *     的精确 tag；工作树脏同样红——发布装配要求能力仓处于干净的 tag 提交；
 *  3. `contract.version` == 能力仓 `wasmnest-contract/src/lib.rs` 的 `PACKAGE_VERSION`；
 *     `contract.packages`（ADR 0061 按包版本化）= 双端生成物里出现过的**全部**包 → 版本
 *     （并集；同名包版本冲突即红），且 `packages['wasmnest:plugin']` == `contract.version`；
 *  4. `contract.witSha256` == 双端组合 WIT 产物指纹：对
 *     `wasmnest-{desktop,mobile}/packages/plugin-sdk-{desktop,mobile}/rust/wit/**` 全部文件
 *     按仓内相对路径升序，逐文件喂 `relpath \0 content \0` 的 sha256（十六进制）；
 *     `--print-hash` 打印当前值（bump WIT 后用它更新 manifest）；
 *  5. `apps` 段覆盖应用仓全部**随包**应用（end 感知：同一 plugin id 可双端各一份，
 *     `ends.<end>.artifact` 必须等于该端 `rustLibrary` + `.wasm`）；`unbundledApps`
 *     显式登记不随宿主安装包分发的应用（当前 ai-chatbox：作为 apps 开发范例保留，
 *     默认不自动构建；产品默认 AI 助手由 Nest 助手承担）——
 *     apps 段与 unbundledApps 必须覆盖应用仓全部端、互斥，且不得指向不存在的应用
 *     （新增应用漏登记 / 退役应用残留都红，不静默漏包）；
 *  6. `repos.apps.tag` ∈ 应用仓 HEAD 的精确 tag 集合（一次发布同一提交会打聚合
 *     `apps-v*` + 各单应用 tag，多 tag 属正常形态；应用仓不是 git 仓时打印显式 skip，
 *     计 warning 但不失败——本地快照布局用；发布装配必须是 git checkout）；
 *  7. `hostRuntime` 段（CONTRACT §2.3）：必填字段齐全、version 为 semver、sourceCommit 为
 *     40 位 hex；libTag / witVersion / sdkVersion / mountContract 与各自真源一致。
 *     `artifacts` **已退役**（2026-10-28：平台仓不再构建 / 发布任何 tar.gz）：字段残留即红
 *     （退役面 fail-visible，防止机器工件线静默回接）。
 *
 * 用法：
 *   node scripts/check-release-manifest.mjs               # 校验
 *   node scripts/check-release-manifest.mjs --print-hash  # 只打印当前 WIT 指纹
 */
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { appsRoot } from './app-paths.mjs'
import { libRoot } from './lib-paths.mjs'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')

/** WIT 产物目录（相对平台仓根；与 compose-wit.mjs 的输出目录一致） */
const WIT_DIRS = [
  'wasmnest-desktop/packages/plugin-sdk-desktop/rust/wit',
  'wasmnest-mobile/packages/plugin-sdk-mobile/rust/wit',
]

/** CONTRACT §2.3：hostRuntime 必填字段（`artifacts` 已退役，见下方退役检查） */
export const HOST_RUNTIME_REQUIRED_FIELDS = Object.freeze([
  'version',
  'sourceCommit',
  'libTag',
  'witVersion',
  'sdkVersion',
  'mountContract',
])

/** 已登记的宿主能力特性标记；未知值不拦截（未来能力可就地扩展），只打印提示 */
export const KNOWN_HOST_RUNTIME_FEATURES = Object.freeze(new Set(['browser']))

/** 严格 semver 数字段（不允许前导零） */
const SEMVER_RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/
const HEX40_RE = /^[0-9a-f]{40}$/i

/** 递归收集目录下全部文件（相对平台仓根的路径），目录不存在时抛错（fail-visible） */
function listFiles(relDir, root) {
  const abs = join(root, relDir)
  if (!existsSync(abs)) throw new Error(`WIT 产物目录不存在: ${abs}（先 pnpm run check:wit / 重拼）`)
  const out = []
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      const p = join(dir, entry.name)
      if (entry.isDirectory()) walk(p)
      else if (entry.isFile()) out.push(relative(root, p))
    }
  }
  walk(abs)
  return out
}

/**
 * 双端组合 WIT 产物指纹。
 *
 * 口径说明：由于 desktop / mobile 的产物目录不同，路径本身参与哈希，
 * 同一版本组合在任何一次装配里得到同一值；任一端 WIT 变一个字节即变值。
 */
export function witFingerprint(root = ROOT) {
  const files = WIT_DIRS.flatMap((relDir) => listFiles(relDir, root)).sort()
  const h = createHash('sha256')
  for (const rel of files) {
    h.update(rel, 'utf8')
    h.update('\0')
    h.update(readFileSync(join(root, rel)))
    h.update('\0')
  }
  return { hash: h.digest('hex'), files }
}

/** 单个 .wit 文本的 package 行（拆包后一个包名一个版本；同一生成物目录内可重复） */
const PACKAGE_LINE_RE = /^package\s+([A-Za-z0-9_.:-]+)@(\d+\.\d+\.\d+);\s*$/m

/**
 * 双端生成物里出现过的全部 WIT 包 → 版本（ADR 0061 `contract.packages` 的真源）。
 *
 * 口径：遍历 `WIT_DIRS` 下**全部** `.wit`（含 `deps/**`），取每个文件的 `package` 行；
 * 同名包在任一处出现不同版本即抛（拆包后同名包只能有一个版本——否则 linker 解析
 * 时就已失败，清单侧同样不允许「两个版本共存」）。WASI 包不进生成物目录，天然不入表。
 */
export function witPackages(root = ROOT) {
  const map = new Map()
  for (const relDir of WIT_DIRS) {
    for (const rel of listFiles(relDir, root)) {
      if (!rel.endsWith('.wit')) continue
      const m = PACKAGE_LINE_RE.exec(readFileSync(join(root, rel), 'utf8'))
      if (!m) throw new Error(`${rel} 缺 \`package <name>@<x.y.z>;\` 行（WIT 生成物形状漂移）`)
      const [, name, version] = m
      const prev = map.get(name)
      if (prev && prev !== version) {
        throw new Error(`同名 WIT 包出现两个版本：${name}@${prev} 与 ${name}@${version}（${rel}）`)
      }
      map.set(name, version)
    }
  }
  return Object.fromEntries([...map.entries()].sort(([a], [b]) => a.localeCompare(b)))
}

/**
 * 宿主壳 ↔ app 整包挂载契约版本（宿主侧真源 `MOUNT_CONTRACT` 常量）。
 * 常量尚未落地（X1 未合并）时返回 null——调用方打印显式 warning，不静默跳过。
 */
export function readMountContractConstant(root = ROOT) {
  const file = join(root, 'wasmnest-desktop', 'src', 'shell', 'mount', 'useAppMount.ts')
  if (!existsSync(file)) return null
  const m = /export const MOUNT_CONTRACT\s*=\s*'([^']+)'/.exec(readFileSync(file, 'utf8'))
  return m ? m[1] : null
}

/**
 * hostRuntime 段校验（CONTRACT §2.3 / §1.2 / §1.4）。
 *
 * @param {object} manifest 已解析的 release-manifest.json
 * @param {{ sdkVersion?: string, mountContract?: string }} truth 各自真源（桌面 SDK 版本 / 宿主 MOUNT_CONTRACT）
 * @returns {{ errors: string[], notices: string[] }} errors 非空即红；notices 只提示（如宿主未发布）
 */
export function validateHostRuntime(manifest, { sdkVersion, mountContract } = {}) {
  const errors = []
  const notices = []
  const fail = (msg) => errors.push(msg)

  const hostRuntime = manifest?.hostRuntime
  if (!hostRuntime || typeof hostRuntime !== 'object' || Array.isArray(hostRuntime)) {
    fail('缺 hostRuntime 段（宿主运行时版本事实；CONTRACT §2.3）')
    return { errors, notices }
  }

  for (const field of HOST_RUNTIME_REQUIRED_FIELDS) {
    const value = hostRuntime[field]
    if (value === undefined || value === null || value === '') fail(`缺 hostRuntime.${field}`)
  }

  if (typeof hostRuntime.version === 'string' && !SEMVER_RE.test(hostRuntime.version)) {
    fail(`hostRuntime.version=${hostRuntime.version} 非 semver（CONTRACT §2.3）`)
  }
  if (typeof hostRuntime.sourceCommit === 'string' && !HEX40_RE.test(hostRuntime.sourceCommit)) {
    fail(`hostRuntime.sourceCommit 必须是 40 位 hex（收到 ${hostRuntime.sourceCommit}）`)
  }
  if (
    typeof hostRuntime.libTag === 'string' &&
    manifest.repos?.lib?.tag &&
    hostRuntime.libTag !== manifest.repos.lib.tag
  ) {
    fail(
      `hostRuntime.libTag=${hostRuntime.libTag} 与 repos.lib.tag=${manifest.repos.lib.tag} 不一致`,
    )
  }
  if (
    typeof hostRuntime.witVersion === 'string' &&
    manifest.contract?.version &&
    hostRuntime.witVersion !== manifest.contract.version
  ) {
    fail(
      `hostRuntime.witVersion=${hostRuntime.witVersion} 与 contract.version=${manifest.contract.version} 不一致（WIT 始终继承宿主 WIT 版本）`,
    )
  }
  if (sdkVersion !== undefined && hostRuntime.sdkVersion !== sdkVersion) {
    fail(`hostRuntime.sdkVersion=${hostRuntime.sdkVersion} 与桌面 SDK 版本=${sdkVersion} 不一致`)
  }
  if (mountContract !== undefined && hostRuntime.mountContract !== mountContract) {
    fail(
      `hostRuntime.mountContract=${hostRuntime.mountContract} 与宿主 MOUNT_CONTRACT=${mountContract} 不一致`,
    )
  }

  // 能力特性标记（可选）：未发布 browser 的宿主可以缺省该字段；存在时只接受
  // 去重后的非空字符串数组。未知能力不拦截（未来能力可就地扩展），但打印提示。
  if ('features' in hostRuntime) {
    const features = hostRuntime.features
    if (!Array.isArray(features)) {
      fail('hostRuntime.features 必须是字符串数组')
    } else {
      const invalid = features.filter(
        (feature) => typeof feature !== 'string' || feature.trim() === '',
      )
      if (invalid.length > 0) {
        fail(`hostRuntime.features 含空值或非字符串: ${JSON.stringify(invalid)}`)
      }
      const duplicates = features.filter((feature, index) => features.indexOf(feature) !== index)
      if (duplicates.length > 0) {
        fail(`hostRuntime.features 含重复项: ${JSON.stringify([...new Set(duplicates)])}`)
      }
      const unknown = features.filter(
        (feature) => typeof feature === 'string' && !KNOWN_HOST_RUNTIME_FEATURES.has(feature),
      )
      if (unknown.length > 0) {
        notices.push(`hostRuntime.features 含未登记能力: ${unknown.join(', ')}（不拦截，仅提示）`)
      }
    }
  }

  // tar.gz 资产线已退役（2026-10-28 用户裁决：平台仓不再构建 / 发布任何 tar.gz）。
  // 字段残留 = 退役面回接：下游会以为还有可下载的机器工件，直接红。
  if ('artifacts' in hostRuntime) {
    fail('hostRuntime.artifacts 已退役：平台仓不再发布 tar.gz（机器工件线已删除，分发走安装包）；请从 release-manifest.json 删掉该字段')
  }

  return { errors, notices }
}

/** 桌面 SDK 版本（发布渠道的 npm 包版本；CONTRACT §2.2） */
function readDesktopSdkVersion(root) {
  const pkgPath = join(root, 'wasmnest-desktop', 'packages', 'plugin-sdk-desktop', 'package.json')
  const pkg = JSON.parse(readFileSync(pkgPath, 'utf8'))
  return pkg.version
}

/**
 * 全量校验：返回 { errors, warnings, notices, manifest }。不打印、不退出（CLI 入口负责）。
 */
export function runManifestCheck({ root = ROOT } = {}) {
  const errors = []
  const warnings = []
  const notices = []
  const fail = (msg) => errors.push(msg)
  const warn = (msg) => warnings.push(msg)

  const manifestPath = join(root, 'release-manifest.json')
  let manifest
  try {
    manifest = JSON.parse(readFileSync(manifestPath, 'utf8'))
  } catch (e) {
    fail(`读取/解析 release-manifest.json 失败: ${e.message}`)
    return { errors, warnings, notices, manifest: null }
  }

  // ==================== 1. schema + product 版本 ====================
  const requireField = (cond, msg) => {
    if (!cond) fail(msg)
  }
  requireField(manifest.product, '缺 product（平台仓 tag）')
  requireField(manifest.repos?.lib?.tag, '缺 repos.lib.tag')
  requireField(manifest.repos?.apps?.tag, '缺 repos.apps.tag')
  requireField(manifest.contract?.package, '缺 contract.package')
  requireField(manifest.contract?.version, '缺 contract.version')
  requireField(manifest.contract?.witSha256, '缺 contract.witSha256')
  requireField(
    manifest.contract?.packages && typeof manifest.contract.packages === 'object' && !Array.isArray(manifest.contract.packages),
    '缺 contract.packages（ADR 0061：全包 → 版本映射）',
  )
  requireField(manifest.apps && Object.keys(manifest.apps).length > 0, '缺 apps 段（或为空）')
  const unbundledApps = manifest.unbundledApps
  if (unbundledApps !== undefined) {
    if (!Array.isArray(unbundledApps) || unbundledApps.length === 0) {
      fail('unbundledApps 必须是非空数组（不随宿主安装包分发的应用 id 清单）')
    } else if (unbundledApps.some((id) => typeof id !== 'string' || id === '')) {
      fail('unbundledApps 每项必须是非空 plugin id 字符串')
    } else if (new Set(unbundledApps).size !== unbundledApps.length) {
      fail('unbundledApps 含重复 plugin id')
    }
  }

  const pkgJson = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'))
  requireField(
    manifest.product === pkgJson.version,
    `product=${manifest.product} 与平台仓 package.json 版本=${pkgJson.version} 不一致`,
  )

  // ==================== 2. 能力仓 HEAD tag == 清单 lib.tag ====================
  // 平台仓不再用 submodule 记录指针，改由 manifest 的 repos.lib.tag 钉住能力仓版本；
  // 校验同时要求工作树干净——脏工作树意味着「构建读到的源码」与「tag 记录的版本」不是
  // 同一个事实，发布装配必须拒绝。
  let libDir = null
  try {
    libDir = libRoot()
  } catch (e) {
    fail(`能力仓路径解析失败: ${e.message}`)
  }
  if (libDir) {
    try {
      const tag = execFileSync('git', ['-C', libDir, 'describe', '--tags', '--exact-match'], {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'pipe'],
      }).trim()
      requireField(
        tag === manifest.repos.lib.tag,
        `能力仓 HEAD tag=${tag} 与 repos.lib.tag=${manifest.repos.lib.tag} 不一致（checkout 对应 tag / 改 manifest）`,
      )
      const dirty = execFileSync('git', ['-C', libDir, 'status', '--porcelain'], { encoding: 'utf8' }).trim()
      requireField(dirty === '', `能力仓工作树不干净（发布装配要求 clean）：\n${dirty}`)
    } catch (e) {
      fail(`能力仓版本校验失败: ${e.message}（${libDir} 不是 git 仓或 HEAD 无精确 tag）`)
    }
  }

  // ==================== 3. contract.version == 契约真源 ====================
  const contractsPath = libDir && join(libDir, 'wasmnest-contract', 'src', 'lib.rs')
  if (contractsPath) {
    try {
      const src = readFileSync(contractsPath, 'utf8')
      const m = /pub const PACKAGE_VERSION: &str = "([^"]+)"/.exec(src)
      const nameM = /pub const PACKAGE_NAME: &str = "([^"]+)"/.exec(src)
      if (!m) fail(`未能从 ${relative(root, contractsPath)} 解析 PACKAGE_VERSION`)
      else
        requireField(
          m[1] === manifest.contract.version,
          `contract.version=${manifest.contract.version} 与 PACKAGE_VERSION=${m[1]} 不一致`,
        )
      if (nameM)
        requireField(
          nameM[1] === manifest.contract.package,
          `contract.package=${manifest.contract.package} 与 PACKAGE_NAME=${nameM[1]} 不一致`,
        )
    } catch (e) {
      fail(`contract 真源读取失败: ${e.message}（${relative(root, contractsPath)}）`)
    }
  }

  // ==================== 4. contract.witSha256 == 双端组合 WIT 指纹 ====================
  try {
    const { hash } = witFingerprint(root)
    requireField(
      hash === manifest.contract.witSha256,
      `contract.witSha256 漂移：manifest=${manifest.contract.witSha256} 实际=${hash}\n` +
        `  （WIT 变更后重拼并更新 manifest：pnpm run check:wit && node scripts/check-release-manifest.mjs --print-hash）`,
    )
  } catch (e) {
    fail(`WIT 指纹计算失败: ${e.message}`)
  }

  // ==================== 4b. contract.packages == 双端生成物现算包表 ====================
  try {
    const actual = witPackages(root)
    const declared = manifest.contract?.packages
    if (declared && typeof declared === 'object' && !Array.isArray(declared)) {
      for (const name of Object.keys(actual)) {
        if (!(name in declared)) {
          fail(`contract.packages 缺 ${name}@${actual[name]}（生成物里存在，清单未登记）`)
        } else if (declared[name] !== actual[name]) {
          fail(
            `contract.packages["${name}"]=${declared[name]} 与生成物实际 ${actual[name]} 不一致`,
          )
        }
      }
      for (const name of Object.keys(declared)) {
        if (!(name in actual)) fail(`contract.packages 多写 ${name}（双端生成物里不存在该包）`)
      }
    }
    requireField(
      actual['wasmnest:plugin'] === manifest.contract?.version,
      `contract.version=${manifest.contract?.version} 必须等于 wasmnest:plugin 包版本=${actual['wasmnest:plugin']}`,
    )
  } catch (e) {
    fail(`contract.packages 校验失败: ${e.message}`)
  }

  // ==================== 5. apps 段覆盖应用仓全部端 ====================
  //
  // 工程分组：`apps/`（L3 产品应用）与 `servers/`（服务型 wasm：L1 基础服务 /
  // L2 内部业务）同一个 `apps` 段表达 —— 判据是 plugin id → 端 → wasm 产物名，
  // 与分组无关；`path` 字段
  // 记录真实相对路径（`apps/<slug>` 或 `servers/<slug>`），装配链据此定位工程。
  try {
    const actual = new Map() // pluginId -> { group, slug, ends: Map<end, rustLibrary> }
    for (const group of ['apps', 'servers']) {
      const groupDir = join(appsRoot(), group)
      if (!existsSync(groupDir)) continue
      for (const slug of readdirSync(groupDir, { withFileTypes: true })
        .filter((d) => d.isDirectory())
        .map((d) => d.name)
        .sort()) {
        for (const end of ['desktop', 'mobile']) {
          const manifestPath = join(groupDir, slug, end, 'plugin.json')
          if (!existsSync(manifestPath)) continue
          const plugin = JSON.parse(readFileSync(manifestPath, 'utf8'))
          if (!plugin.id || !plugin.rustLibrary) {
            fail(`${relative(root, manifestPath)} 缺 id / rustLibrary`)
            continue
          }
          if (!actual.has(plugin.id)) actual.set(plugin.id, { group, slug, ends: new Map() })
          actual.get(plugin.id).ends.set(end, plugin.rustLibrary)
        }
      }
    }

    // 不随包应用（当前 ai-chatbox，作为 apps 开发范例保留）：必须显式登记，防止
    // 「新增应用忘登记」静默漏包；与 apps 段互斥，防止同一应用既下载成品包又声明不随包。
    const unbundled = new Set(
      Array.isArray(manifest.unbundledApps)
        ? manifest.unbundledApps.filter((id) => typeof id === 'string' && id !== '')
        : [],
    )
    for (const id of unbundled) {
      if (manifest.apps?.[id]) {
        fail(`plugin id ${id} 同时出现在 apps 与 unbundledApps（随包与不随包只能二选一）`)
      }
      if (!actual.has(id)) {
        fail(`unbundledApps 多写 plugin id ${id}（应用仓不存在）`)
      }
    }

    for (const [id, { group, slug, ends }] of actual) {
      const entry = manifest.apps[id]
      if (!entry) {
        if (unbundled.has(id)) continue
        fail(
          `manifest.apps 缺 plugin id ${id}（应用仓 ${group}/${slug}，端 ${[...ends.keys()].join('/')}）；` +
            '随包应用登记到 apps 段，不随宿主打包的登记到 unbundledApps',
        )
        continue
      }
      requireField(
        entry.path === `${group}/${slug}`,
        `manifest.apps["${id}"].path=${entry.path} 与应用仓实际 ${group}/${slug} 不一致`,
      )
      // 随包分发的成品包钉法（scripts/vendor-apps.mjs 消费）：version 必须 semver，
      // desktop 端必须钉 package（应用仓 app-release 的固定命名）+ sha256。
      requireField(
        typeof entry.version === 'string' && SEMVER_RE.test(entry.version),
        `manifest.apps["${id}"].version 缺失或非 semver（安装包里的应用版本必须钉住，不接受 latest）`,
      )
      const desktopEnd = entry.ends?.desktop
      if (desktopEnd) {
        const expectedPackage = `${slug}-desktop-v${entry.version}.zip`
        requireField(
          desktopEnd.package === expectedPackage,
          `manifest.apps["${id}"].ends.desktop.package=${desktopEnd.package} 与应用仓命名规则=${expectedPackage} 不一致`,
        )
        requireField(
          typeof desktopEnd.sha256 === 'string' && /^[0-9a-f]{64}$/.test(desktopEnd.sha256),
          `manifest.apps["${id}"].ends.desktop.sha256 必须是 64 位小写 hex（安装包靠它校验收到的成品包）`,
        )
      }
      const declaredEnds = Object.keys(entry.ends ?? {})
      for (const [end, rustLibrary] of ends) {
        if (!declaredEnds.includes(end)) {
          fail(`manifest.apps["${id}"].ends 缺 ${end}（应用仓 ${group}/${slug}/${end} 实存）`)
          continue
        }
        const expectedArtifact = `${rustLibrary}.wasm`
        requireField(
          entry.ends[end].artifact === expectedArtifact,
          `manifest.apps["${id}"].ends.${end}.artifact=${entry.ends[end].artifact} ` +
            `与 ${relative(root, join(appsRoot(), group, slug, end, 'plugin.json'))} rustLibrary 推导值=${expectedArtifact} 不一致`,
        )
      }
      for (const end of declaredEnds) {
        if (!ends.has(end))
          fail(
            `manifest.apps["${id}"].ends 多写 ${end}（应用仓 ${group}/${slug}/${end} 无 plugin.json）`,
          )
      }
    }
    for (const id of Object.keys(manifest.apps)) {
      if (!actual.has(id)) fail(`manifest.apps 多写 plugin id ${id}（应用仓不存在）`)
    }
  } catch (e) {
    fail(`apps 段校验失败: ${e.message}（应用仓缺失时按 R1 布局摆放或设 WASMNEST_APPS_ROOT）`)
  }

  // ==================== 6. repos.apps.tag == 应用仓 HEAD tag ====================
  // 应用仓一次发布会在同一提交上打多个 tag（聚合 `apps-v*` + 各单应用 `<slug>-v*`），
  // `git describe --exact-match` 只返回其中一个（选择不确定）——按 tag 集合判定：
  // HEAD 的精确 tag 集合必须包含清单钉的 `repos.apps.tag`。
  try {
    const appsDir = appsRoot()
    if (existsSync(join(appsDir, '.git'))) {
      const tags = execFileSync('git', ['-C', appsDir, 'tag', '--points-at', 'HEAD'], {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'pipe'],
      })
        .split(/\r?\n/)
        .map((t) => t.trim())
        .filter(Boolean)
      requireField(
        tags.includes(manifest.repos.apps.tag),
        `应用仓 HEAD 的精确 tag 集合=[${tags.join(', ')}] 不含 repos.apps.tag=${manifest.repos.apps.tag}`,
      )
    } else {
      warn(`[skip] 应用仓 ${appsDir} 不是 git 仓（本地快照布局），无法核对 repos.apps.tag——发布装配必须 git checkout`)
    }
  } catch (e) {
    fail(`应用仓 tag 校验失败: ${e.message}（HEAD 无精确 tag？拉取时按 tag checkout）`)
  }

  // ==================== 7. hostRuntime 段 ====================
  try {
    const sdkVersion = readDesktopSdkVersion(root)
    const mountContract = readMountContractConstant(root)
    if (mountContract === null) {
      warn(
        '宿主 MOUNT_CONTRACT 常量尚未落地（wasmnest-desktop/src/shell/mount/useAppMount.ts），' +
          'hostRuntime.mountContract 暂只做存在性校验',
      )
    }
    const result = validateHostRuntime(manifest, {
      sdkVersion,
      mountContract: mountContract ?? undefined,
    })
    for (const e of result.errors) fail(`hostRuntime: ${e}`)
    for (const n of result.notices) notices.push(n)

    // 7b. 桌面宿主版本三处一致（set-host-version 的同步契约）：显示版本与 updater
    // 的 current_version 都取构建上下文 version，但静态真源仍须同值——任一处漂移
    // 都会再次出现「设置页显示旧版本、检查更新却按新版本判定」。发布构建的
    // `--config {"version": product}` 只覆盖命令内参数，不改这些文件。
    if (typeof manifest.hostRuntime?.version === 'string') {
      const expected = manifest.hostRuntime.version
      const confPath = join(root, 'wasmnest-desktop', 'src-tauri', 'tauri.conf.json')
      const confVersion = JSON.parse(readFileSync(confPath, 'utf8')).version
      if (confVersion !== expected) {
        fail(
          `hostRuntime: 桌面 tauri.conf.json version=${confVersion} 与 hostRuntime.version=${expected} 不一致` +
            `（跑 node scripts/set-host-version.mjs ${expected} 同步）`,
        )
      }
      const cargoPath = join(root, 'wasmnest-desktop', 'src-tauri', 'Cargo.toml')
      const packageSection = /\[package\]([\s\S]*?)(?:\n\[|$)/.exec(readFileSync(cargoPath, 'utf8'))?.[1] ?? ''
      const cargoVersion = /^\s*version\s*=\s*"([^"]+)"/m.exec(packageSection)?.[1]
      if (cargoVersion !== expected) {
        fail(
          `hostRuntime: 桌面 src-tauri/Cargo.toml [package].version=${cargoVersion ?? '(未解析到)'}` +
            ` 与 hostRuntime.version=${expected} 不一致（跑 node scripts/set-host-version.mjs ${expected} 同步）`,
        )
      }
    }
  } catch (e) {
    fail(`hostRuntime 段校验失败: ${e.message}`)
  }

  return { errors, warnings, notices, manifest }
}

// ==================== CLI ====================
const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)

if (isMain) {
  if (process.argv.includes('--print-hash')) {
    const { hash, files } = witFingerprint()
    console.log(`WIT 指纹（${files.length} 文件）: sha256:${hash}`)
    process.exit(0)
  }

  const { errors, warnings, notices, manifest } = runManifestCheck()
  for (const w of warnings) console.warn(`[manifest][warn] ${w}`)
  for (const n of notices) console.log(`[manifest][info] ${n}`)
  if (errors.length > 0) {
    console.error(`[manifest] 失败 ${errors.length} 项：`)
    for (const e of errors) console.error(`  - ${e}`)
    process.exit(1)
  }
  const hostRuntime = manifest.hostRuntime
  console.log(
    `[manifest] ok：product=${manifest.product} lib=${manifest.repos.lib.tag} apps=${manifest.repos.apps.tag} ` +
      `contract=${manifest.contract.package}@${manifest.contract.version}（${Object.keys(manifest.apps).length} 随包 app id，` +
      `${manifest.unbundledApps?.length ?? 0} unbundled） ` +
      `host=${hostRuntime.version}`,
  )
}

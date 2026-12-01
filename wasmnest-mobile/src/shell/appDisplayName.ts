/**
 * 应用展示名的本地化解析
 *
 * 只影响展示：应用 id / 路由 / 命令面 / 图标等一律不读本地化名。规则与宿主
 * 清单层（`PluginManifest::display_name`）一致——精确 locale → 主语言
 * （`zh-CN` → `zh`）→ 缺省 locale → 其主语言 → manifest `name`。
 * 大小写不敏感，空白本地化值视同未声明。
 */

import i18n from '@/locales'

/** 当前宿主语言标签（vue-i18n 非 legacy 模式下 locale 是 ref） */
export function currentHostLocale(): string {
  const locale = i18n.global.locale
  return typeof locale === 'string' ? locale : locale.value
}

/** 宿主缺省语言标签（fallbackLocale 可能是 string / 数组 / 映射） */
export function hostFallbackLocale(): string {
  const value: unknown = i18n.global.fallbackLocale
  if (typeof value === 'string') return value
  if (Array.isArray(value) && typeof value[0] === 'string') return value[0]
  if (value && typeof value === 'object') {
    const first = Object.keys(value)[0]
    if (first) return first
  }
  return 'zh-CN'
}

/** 取语言标签的主语言子标签（`zh-CN` / `zh_CN` → `zh`） */
function languageOf(tag: string): string {
  return tag.split(/[-_]/)[0] ?? tag
}

/** 语言标签归一化（小写、去空白、`_` 归一为 `-`），用于大小写不敏感匹配 */
function normalize(tag: string): string {
  return tag.trim().toLowerCase().replace(/_/g, '-')
}

/**
 * 按当前语言解析应用展示名
 *
 * @param nameI18n manifest `nameI18n`（缺省 = 未声明本地化名）
 * @param name manifest `name`（缺省展示名与回退值）
 * @param locale 当前语言标签
 * @param fallbackLocale 宿主缺省语言标签
 */
export function resolveLocalizedName(
  nameI18n: Record<string, string> | undefined,
  name: string,
  locale: string,
  fallbackLocale: string,
): string {
  if (!nameI18n) return name

  const candidates = new Map<string, string>()
  for (const [key, value] of Object.entries(nameI18n)) {
    // 清单来自外部安装包：形状不可信，只接受非空白字符串
    if (typeof value !== 'string' || value.trim() === '') continue
    candidates.set(normalize(key), value)
  }

  for (const tag of [locale, languageOf(locale), fallbackLocale, languageOf(fallbackLocale)]) {
    const hit = candidates.get(normalize(tag))
    if (hit) return hit
  }
  return name
}

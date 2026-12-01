/**
 * 应用展示名本地化解析：回退顺序与清单形状防御
 *
 * 只锁展示层选择规则；应用 id / 路由等寻址面不读本地化名。
 */
import { describe, expect, it } from 'vitest'
import { resolveLocalizedName } from '@/shell/appDisplayName'

describe('resolveLocalizedName', () => {
  const nameI18n = {
    'zh-CN': '语音输入',
    zh: '语音输入（通用）',
    en: 'Voice Input',
    fr: 'Entrée vocale',
  }

  it('精确 locale 优先', () => {
    expect(resolveLocalizedName(nameI18n, 'Fallback', 'zh-CN', 'zh-CN')).toBe('语音输入')
    expect(resolveLocalizedName(nameI18n, 'Fallback', 'en', 'zh-CN')).toBe('Voice Input')
  })

  it('只有主语言时退到主语言', () => {
    expect(resolveLocalizedName(nameI18n, 'Fallback', 'zh-TW', 'zh-CN')).toBe('语音输入（通用）')
    expect(resolveLocalizedName(nameI18n, 'Fallback', 'fr-CA', 'zh-CN')).toBe('Entrée vocale')
  })

  it('本语言缺省时回退到宿主缺省语言', () => {
    expect(resolveLocalizedName(nameI18n, 'Fallback', 'ja', 'zh-CN')).toBe('语音输入')
    expect(resolveLocalizedName(nameI18n, 'Fallback', 'ja', 'en')).toBe('Voice Input')
  })

  it('语言标签大小写与下划线不敏感', () => {
    expect(resolveLocalizedName(nameI18n, 'Fallback', 'ZH-cn', 'zh-CN')).toBe('语音输入')
    expect(resolveLocalizedName({ zh_CN: '语音输入' }, 'Fallback', 'zh-CN', 'zh-CN')).toBe(
      '语音输入',
    )
  })

  it('未声明本地化名或空白值 → manifest name', () => {
    expect(resolveLocalizedName(undefined, 'Fallback', 'zh-CN', 'zh-CN')).toBe('Fallback')
    expect(resolveLocalizedName({}, 'Fallback', 'zh-CN', 'zh-CN')).toBe('Fallback')
    expect(resolveLocalizedName({ 'zh-CN': '   ' }, 'Fallback', 'zh-CN', 'zh-CN')).toBe('Fallback')
  })

  it('非法值（非字符串）视同未声明', () => {
    const dirty = { 'zh-CN': 42 } as unknown as Record<string, string>
    expect(resolveLocalizedName(dirty, 'Fallback', 'zh-CN', 'zh-CN')).toBe('Fallback')
  })
})

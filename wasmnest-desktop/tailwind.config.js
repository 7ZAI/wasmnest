/** @type {import('tailwindcss').Config} */
export default {
  content: [
    './index.html',
    // 桌面 UI 宿主修正（2026-10-17）：宿主前端恢复 src/**（新 UI 宿主 = 方案 C 壳），
    // Tailwind 只在宿主编译一次；各 wasm app 前端是独立构建的挂载包，其 Tailwind
    // 类由各 app 自己的构建（tailwind 插件 + content=app src）编译，宿主不再扫描。
    './src/**/*.{vue,js,ts,jsx,tsx}',
    // 共享 SDK 组件：宿主/插件共用（@binblink/wasmnest-plugin-sdk-desktop/ui 的 Select 等），
    // 不含此路径则组件的 fixed/max-h 等布局类缺失，面板定位异常
    './packages/plugin-sdk-desktop/src/**/*.{vue,js,ts,jsx,tsx}',
  ],
  darkMode: 'class',
  theme: {
    extend: {
      colors: {
        primary: {
          50: '#f0f9ff',
          100: '#e0f2fe',
          200: '#bae6fd',
          300: '#7dd3fc',
          400: '#38bdf8',
          500: '#0ea5e9',
          600: '#3B82F6',
          700: '#0369a1',
          800: '#075985',
          900: '#0c4a6e',
          950: '#082f49',
        },
        dark: {
          50: '#f8fafc',
          100: '#f1f5f9',
          200: '#e2e8f0',
          300: '#cbd5e1',
          400: '#94a3b8',
          500: '#64748b',
          600: '#475569',
          650: '#3d4f63',
          700: '#334155',
          750: '#2d3a4f',
          800: '#1e293b',
          850: '#172033',
          900: '#0f172a',
          950: '#020617',
        },
        page: 'var(--bg-page)',
        card: 'var(--bg-card)',
        sidebar: 'var(--bg-sidebar)',
        brand: {
          DEFAULT: 'var(--color-primary)',
          light: 'var(--color-primary-light)',
        },
      },
      /* 字号统一走 --ui-scale 等比缩放（默认像素值与 Tailwind 原生一致，scale=1 时外观不变） */
      /* 字号必须显式带行高：v3 下这里只设字号，行高由 :root 的 1.5 继承下来；
         v4 会给覆盖过的字号补默认相对行高（text-xs ≈ 1.333），不钉住就会改变行距。
         行高写成无单位数值，与原来的继承口径一致（随字号等比）。 */
      fontSize: {
        xs: ['calc(12px * var(--ui-scale))', { lineHeight: '1.5' }],
        sm: ['calc(14px * var(--ui-scale))', { lineHeight: '1.5' }],
        base: ['calc(16px * var(--ui-scale))', { lineHeight: '1.5' }],
        lg: ['calc(18px * var(--ui-scale))', { lineHeight: '1.5' }],
        xl: ['calc(20px * var(--ui-scale))', { lineHeight: '1.5' }],
        '2xl': ['calc(24px * var(--ui-scale))', { lineHeight: '1.5' }],
        '3xl': ['calc(30px * var(--ui-scale))', { lineHeight: '1.5' }],
      },
      fontFamily: {
        sans: ['Inter', 'system-ui', 'sans-serif'],
        mono: ['Consolas', 'Monaco', 'monospace'],
      },
      borderRadius: {
        card: 'var(--radius-card)',
        btn: 'var(--radius-button)',
        input: 'var(--radius-input)',
        tag: 'var(--radius-tag)',
        nav: 'var(--radius-nav)',
      },
      boxShadow: {
        xs: '0 1px 2px 0 rgb(0 0 0 / 0.04)',
        card: 'var(--shadow-card)',
        'card-hover': 'var(--shadow-card-hover)',
        'input-focus': 'var(--shadow-input-focus)',
      },
    },
  },
  plugins: [],
}

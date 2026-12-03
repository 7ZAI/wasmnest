<template>
  <section class="shell-card card-frame">
    <div class="shell-card-head">
      <h3 class="shell-card-title">
        <!-- 卡头图标：缺省是壳内 glyph 表里的名字；应用卡片要显示应用自带图标
             （`<img>`），由调用方经 `#icon` 槽替换（两处同一位置，不并排两枚图标）。 -->
        <slot name="icon">
          <ShellIcon v-if="icon" :name="icon" :size="14" />
        </slot>
        <span>{{ title }}</span>
      </h3>
      <!-- 卡头动作：与标题同一行的入口按钮（打开 / 复位），不再另起一行占一条卡身 -->
      <slot name="action" />
    </div>
    <p v-if="desc" class="shell-card-desc">{{ desc }}</p>
    <slot />
  </section>
</template>

<script setup lang="ts">
/**
 * ShellCard — 壳内统一卡片容器（系统页 / 应用详情通用）
 * 标准 --radius-card 圆角 + 分组标题 + 描述 + 内容插槽。
 */
import ShellIcon from './ShellIcon.vue'

withDefaults(
  defineProps<{
    title: string
    desc?: string
    icon?: string
  }>(),
  { icon: '', desc: '' },
)
</script>

<style scoped>
.shell-card {
  display: flex;
  flex-direction: column;
  gap: 11px;
  background: var(--bg-card);
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  padding: 14px 16px;
}
/* 壁纸开启时卡片轻透（surface ladder 的「内容面」档）：背后只有壳根壁纸，
   透出一点色相即可，不加 backdrop-filter——柔和渐变模糊后看不出差异，只多一层合成。
   无壁纸（.shell-wall 缺席）时保持实心：透出 --bg-page 只会让卡面发灰，没有收益。
   祖先选择器直接裸写（不用 :global）：scoped 编译器会把属性选择器落在 .shell-card 上；
   :global() 后面的后代选择器会被丢掉（见 SplashLoading 的踩坑注释）。 */
.shell-wall .shell-card {
  background: var(--bg-veil);
}
.shell-card-head {
  display: flex;
  align-items: center;
  gap: 10px;
}
.shell-card-title {
  display: flex;
  align-items: center;
  gap: 9px;
  flex: 1;
  min-width: 0;
  font-size: calc(14px * var(--ui-scale));
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}
/* 卡头图标降一档灰：标题是主语，图标是识别锚点 */
.shell-card-title svg {
  color: var(--text-secondary);
  flex-shrink: 0;
}
.shell-card-desc {
  font-size: calc(12px * var(--ui-scale));
  color: var(--text-tertiary);
  line-height: 1.55;
  margin-top: -5px;
}
</style>

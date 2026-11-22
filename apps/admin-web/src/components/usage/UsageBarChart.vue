<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'

import { useI18n, type Locale } from '@/composables/useI18n'

import { compactNumber, formatBucketTime, localeTag, type UsageBucket, type UsageChartPoint } from './usageFormat'

const props = defineProps<{
  series: UsageChartPoint[]
  bucket: UsageBucket
  locale: Locale
}>()

const { t } = useI18n()

const HEIGHT = 220
const PLOT_LEFT = 40
const PLOT_TOP = 10
const PLOT_BOTTOM = 196
const PLOT_HEIGHT = PLOT_BOTTOM - PLOT_TOP

// Draw in real pixels so the plot fills its panel instead of letterboxing a fixed viewBox.
const frame = ref<HTMLElement>()
const width = ref(720)
let observer: ResizeObserver | undefined
onMounted(() => {
  if (!frame.value || typeof ResizeObserver === 'undefined') return
  observer = new ResizeObserver(([entry]) => {
    if (entry && entry.contentRect.width > 0) width.value = Math.round(entry.contentRect.width)
  })
  observer.observe(frame.value)
})
onBeforeUnmount(() => observer?.disconnect())
const plotRight = computed(() => width.value)
const plotWidth = computed(() => plotRight.value - PLOT_LEFT)
const GAP = 5
const MAX_BAR_WIDTH = 48
const MAX_LABELS = 12

const activeIndex = ref<number | null>(null)
const numberFormat = computed(() => new Intl.NumberFormat(localeTag(props.locale)))
const maxTotal = computed(() =>
  Math.max(1, ...props.series.map((point) => point.counts.input_tokens + point.counts.output_tokens)),
)
const slotWidth = computed(() => (props.series.length ? plotWidth.value / props.series.length : 0))

const yTicks = computed(() =>
  [0, 0.5, 1].map((ratio) => ({
    y: PLOT_BOTTOM - ratio * PLOT_HEIGHT,
    label: compactNumber(ratio * maxTotal.value),
    grid: ratio > 0,
  })),
)

const bars = computed(() => {
  const labelStep = Math.max(1, Math.ceil(props.series.length / MAX_LABELS))
  const scale = PLOT_HEIGHT / maxTotal.value
  return props.series.map((point, index) => {
    const { input_tokens: input, output_tokens: output } = point.counts
    const slot = slotWidth.value
    const barWidth = Math.max(1, Math.min(MAX_BAR_WIDTH, slot - GAP))
    const slotX = PLOT_LEFT + index * slot
    const centerX = slotX + slot / 2
    const inputHeight = input * scale
    const outputHeight = output * scale
    return {
      slotX,
      slotWidth: slot,
      centerX,
      centerPercent: (centerX / width.value) * 100,
      x: centerX - barWidth / 2,
      width: barWidth,
      inputY: PLOT_BOTTOM - inputHeight,
      inputHeight,
      outputY: PLOT_BOTTOM - inputHeight - outputHeight,
      outputHeight,
      showLabel: index % labelStep === 0,
      label: formatBucketTime(point.period_start, props.bucket, props.locale, 'axis'),
      ariaLabel: [
        formatBucketTime(point.period_start, props.bucket, props.locale, 'full'),
        `${t('providerDetail.usage.input')} ${numberFormat.value.format(input)}`,
        `${t('providerDetail.usage.output')} ${numberFormat.value.format(output)}`,
        `${t('providerDetail.usage.requests')} ${numberFormat.value.format(point.counts.requests)}`,
        `${t('inferenceApi.usage.failures')} ${numberFormat.value.format(point.counts.failures)}`,
      ].join(' · '),
    }
  })
})

const activeBar = computed(() => (activeIndex.value === null ? undefined : bars.value[activeIndex.value]))
const activePoint = computed(() => (activeIndex.value === null ? undefined : props.series[activeIndex.value]))
const tooltipLeft = computed(() => Math.min(88, Math.max(12, activeBar.value?.centerPercent ?? 0)))
</script>

<template>
  <div class="space-y-2" data-usage-bar-chart>
    <div class="flex items-center gap-3 text-xs text-muted-foreground">
      <span class="inline-flex items-center gap-1.5"><i class="size-2 rounded-sm bg-sky-500" aria-hidden="true" />{{ t('providerDetail.usage.input') }}</span>
      <span class="inline-flex items-center gap-1.5"><i class="size-2 rounded-sm bg-violet-500" aria-hidden="true" />{{ t('providerDetail.usage.output') }}</span>
    </div>
    <div ref="frame" class="relative">
      <svg
        :viewBox="`0 0 ${width} ${HEIGHT}`"
        role="img"
        :aria-label="t('providerDetail.usage.chartLabel')"
        class="block h-[220px] w-full"
        preserveAspectRatio="none"
        @mouseleave="activeIndex = null"
      >
        <g v-for="tick in yTicks" :key="tick.y">
          <line v-if="tick.grid" :x1="PLOT_LEFT" :x2="plotRight" :y1="tick.y" :y2="tick.y" class="stroke-border/50" stroke-dasharray="3 3" />
          <text :x="PLOT_LEFT - 6" :y="tick.y + 3" text-anchor="end" class="fill-muted-foreground text-[10px]">{{ tick.label }}</text>
        </g>
        <line :x1="PLOT_LEFT" :x2="plotRight" :y1="PLOT_BOTTOM" :y2="PLOT_BOTTOM" class="stroke-border" />
        <g
          v-for="(bar, index) in bars"
          :key="index"
          tabindex="0"
          role="img"
          :aria-label="bar.ariaLabel"
          class="outline-none"
          @mouseenter="activeIndex = index"
          @focus="activeIndex = index"
          @mouseleave="activeIndex = null"
          @blur="activeIndex = null"
        >
          <rect :x="bar.slotX" :y="PLOT_TOP" :width="bar.slotWidth" :height="PLOT_HEIGHT" :class="activeIndex === index ? 'fill-muted/50' : 'fill-transparent'" />
          <rect :x="bar.x" :y="bar.inputY" :width="bar.width" :height="bar.inputHeight" rx="2" class="fill-sky-500" />
          <rect :x="bar.x" :y="bar.outputY" :width="bar.width" :height="bar.outputHeight" rx="2" class="fill-violet-500" />
          <text v-if="bar.showLabel" :x="bar.centerX" :y="HEIGHT - 4" text-anchor="middle" class="fill-muted-foreground text-[10px]">{{ bar.label }}</text>
        </g>
      </svg>
      <div
        v-if="activeBar && activePoint"
        data-usage-tooltip
        class="pointer-events-none absolute top-0 z-10 w-44 -translate-x-1/2 rounded-md border border-border bg-popover p-2 text-xs text-popover-foreground shadow-md"
        :style="{ left: `${tooltipLeft}%` }"
      >
        <p class="font-medium">{{ formatBucketTime(activePoint.period_start, bucket, locale, 'full') }}</p>
        <dl class="mt-1 grid grid-cols-[1fr_auto] gap-x-2 gap-y-0.5 tabular-nums">
          <dt class="text-muted-foreground">{{ t('providerDetail.usage.input') }}</dt>
          <dd>{{ numberFormat.format(activePoint.counts.input_tokens) }}</dd>
          <dt class="text-muted-foreground">{{ t('providerDetail.usage.output') }}</dt>
          <dd>{{ numberFormat.format(activePoint.counts.output_tokens) }}</dd>
          <dt class="text-muted-foreground">{{ t('providerDetail.usage.requests') }}</dt>
          <dd>{{ numberFormat.format(activePoint.counts.requests) }}</dd>
          <dt class="text-muted-foreground">{{ t('inferenceApi.usage.failures') }}</dt>
          <dd>{{ numberFormat.format(activePoint.counts.failures) }}</dd>
        </dl>
      </div>
    </div>
  </div>
</template>

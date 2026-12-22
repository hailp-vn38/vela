<script setup lang="ts">
import { useId } from 'vue'

import type { ProviderType } from '@/domain/admin'
import { chosenThought, nodes, noise, samples, speech, thoughts, voice, words } from './signal-shapes'

/** What the sound looks like inside one stage. A stage that cannot run is a broken flat line. */
defineProps<{ type: ProviderType; index: number; count: number; connected: boolean }>()
const gradient = useId()
const hue = (share: number) => `color-mix(in oklab, var(--studio-cyan) ${share * 100}%, var(--studio-violet))`
</script>

<template>
  <svg class="shape" viewBox="0 0 300 160" preserveAspectRatio="none" aria-hidden="true">
    <defs>
      <linearGradient :id="gradient" gradientUnits="userSpaceOnUse" x1="0" x2="300" y1="0" y2="0">
        <stop offset="0" :style="{ stopColor: hue(index / count) }" />
        <stop offset="1" :style="{ stopColor: hue((index + 1) / count) }" />
      </linearGradient>
    </defs>
    <path v-if="!connected" d="M0 80H118M182 80H300" class="broken" />
    <g v-else :stroke="`url(#${gradient})`">
      <template v-if="type === 'vad'">
        <path :d="noise" class="quiet" />
        <path :d="voice" class="moving" />
      </template>
      <template v-else-if="type === 'asr'">
        <path v-for="(d, i) in samples" :key="d" :d="d" class="thick moving" :style="{ animationDelay: `${i * -0.13}s` }" />
        <path v-for="d in words" :key="d" :d="d" class="thick" />
      </template>
      <template v-else-if="type === 'llm'">
        <path v-for="d in thoughts" :key="d" :d="d" class="faint" />
        <path :d="chosenThought" class="bold" />
        <path v-for="d in nodes" :key="d" :d="d" class="node" />
      </template>
      <template v-else>
        <path v-for="(d, i) in speech" :key="d" :d="d" class="moving" :class="i ? 'faint' : 'bold'" :style="{ animationDelay: `${i * -0.3}s` }" />
      </template>
    </g>
  </svg>
</template>

<style scoped>
.shape { display: block; width: 100%; height: 100%; overflow: visible; }
.shape path { fill: none; stroke-width: 1.75; stroke-linecap: round; stroke-linejoin: round; vector-effect: non-scaling-stroke; }
.shape .bold { stroke-width: 3; }
.shape .thick { stroke-width: 4; }
.shape .faint { stroke-width: 1.25; opacity: .38; }
.shape .node { stroke-width: 8; }
.shape .quiet { stroke: var(--muted-foreground); opacity: .7; }
.shape .broken { stroke: var(--warning); stroke-width: 2; stroke-dasharray: 2 8; }
.moving { transform-origin: 150px 80px; }
[data-talking="true"] .moving { animation: talk 1.1s ease-in-out infinite alternate; }
@keyframes talk { from { transform: scaleY(.45); } to { transform: scaleY(1.08); } }
@media (prefers-reduced-motion: reduce) { [data-talking="true"] .moving { animation: none; } }
</style>

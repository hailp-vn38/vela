<script setup lang="ts">
import { FileSearch } from '@lucide/vue'
import { onMounted, ref } from 'vue'

import { formatApiError } from '@/api/errors'
import { knowledgeReviewsApi, type WikiReview } from '@/api/knowledge-reviews'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { useI18n } from '@/composables/useI18n'

const { t } = useI18n()
const reviews = ref<WikiReview[]>([])
const busy = ref(false)
const failure = ref('')

async function run(work: () => Promise<void>) {
  busy.value = true
  failure.value = ''
  try {
    await work()
    reviews.value = await knowledgeReviewsApi.list()
  } catch (cause) {
    failure.value = formatApiError(cause)
  } finally { busy.value = false }
}

onMounted(() => run(async () => {}))
</script>

<template>
  <Card v-if="reviews.length || failure" data-knowledge-reviews>
    <CardHeader>
      <CardTitle class="flex items-center gap-2">
        <FileSearch class="size-5 text-studio-violet" aria-hidden="true" />
        <span>{{ t('knowledgeReview.title') }}</span>
        <Badge variant="outline" class="ml-auto font-normal">{{ reviews.length }}</Badge>
      </CardTitle>
      <CardDescription>{{ t('knowledgeReview.body') }}</CardDescription>
    </CardHeader>
    <CardContent class="space-y-4">
      <p v-if="failure" class="text-sm text-destructive" role="alert">{{ failure }}</p>
      <article v-for="review in reviews" :key="review.source_rel_path"
        class="space-y-3 rounded-lg border border-border p-4" data-knowledge-review>
        <header class="flex flex-wrap items-center gap-2 text-sm">
          <h3 class="break-all font-semibold">{{ review.source_rel_path }}</h3>
          <Badge v-if="review.sections_total" variant="secondary">
            {{ t('knowledgeReview.coverage') }}: {{ review.sections_covered }}/{{ review.sections_total }}
          </Badge>
        </header>
        <p v-if="!review.findings.length" class="text-sm text-muted-foreground">{{ t('knowledgeReview.unfinished') }}</p>
        <ul v-else class="space-y-3 text-sm">
          <li v-for="(finding, index) in review.findings" :key="index" class="space-y-1">
            <div class="flex flex-wrap items-center gap-2">
              <Badge variant="outline">{{ t(`knowledgeReview.${finding.kind}`) }}</Badge>
              <span class="break-all text-xs text-muted-foreground">{{ finding.page }}</span>
            </div>
            <p>{{ finding.detail }}</p>
            <blockquote class="border-l-2 border-border pl-3 text-xs text-muted-foreground"
              :aria-label="t('knowledgeReview.quote')">{{ finding.quote }}</blockquote>
          </li>
        </ul>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" size="sm" :disabled="busy" data-review-accept
            @click="run(() => knowledgeReviewsApi.accept(review.source_rel_path))">
            {{ t('knowledgeReview.accept') }}
          </Button>
          <Button size="sm" :disabled="busy" data-review-reject
            @click="run(() => knowledgeReviewsApi.reject(review.source_rel_path))">
            {{ t(review.findings.length ? 'knowledgeReview.reject' : 'knowledgeReview.retry') }}
          </Button>
        </div>
      </article>
    </CardContent>
  </Card>
</template>

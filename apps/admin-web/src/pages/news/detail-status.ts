import type { NewsArticleSummary } from '@/api/types/news'
import type { useI18n } from '@/composables/useI18n'

type Translate = ReturnType<typeof useI18n>['t']

/** Label for how much of an article's content was fetched. */
export function detailStatusLabel(article: Pick<NewsArticleSummary, 'detail_status' | 'detail_error'>, t: Translate) {
  switch (article.detail_status) {
    case 'ready': return t('news.detailReady')
    case 'partial': return t('news.detailPartial')
    case 'summary_only': return t('news.detailSummaryOnly')
    case 'failed': return t('news.detailFailed', { reason: failureReason(article.detail_error, t) })
    default: return t('news.detailPending')
  }
}

function failureReason(error: string | null, t: Translate) {
  if (error?.startsWith('http_')) return t('news.detailErrorHttp', { status: error.slice(5) })
  if (error === 'blocked') return t('news.detailErrorBlocked')
  if (error === 'timeout') return t('news.detailErrorTimeout')
  if (error === 'empty') return t('news.detailErrorEmpty')
  return t('news.detailErrorFailed')
}

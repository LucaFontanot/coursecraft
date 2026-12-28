import { useData } from 'vitepress'
import { computed } from 'vue'
import type { LocaleKey } from '../../site'
import { en, type Features } from './en'
import { it } from './it'

// Apart from the other texts, so that the other pages do not load them.
const all: Record<LocaleKey, Features> = { root: en, it }

/** The texts of the features page in the page's language. */
export function useFeatures() {
  const { localeIndex } = useData()
  return computed(() => all[localeIndex.value as LocaleKey] ?? en)
}

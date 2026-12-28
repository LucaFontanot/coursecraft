import { useData } from 'vitepress'
import { computed } from 'vue'
import type { LocaleKey } from '../site'
import { en, type Content } from './en'
import { it } from './it'

const all: Record<LocaleKey, Content> = { root: en, it }

/** The texts of the page's language. */
export function useContent() {
  const { localeIndex } = useData()
  return computed(() => all[localeIndex.value as LocaleKey] ?? en)
}

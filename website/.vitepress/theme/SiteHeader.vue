<script setup lang="ts">
import { useData } from 'vitepress'
import { computed } from 'vue'
import { useContent } from '../content'
import { LOCALES, REPO, type LocaleKey } from '../site'

const { localeIndex } = useData()
const t = useContent()
const home = computed(() => LOCALES[localeIndex.value as LocaleKey].path)
</script>

<template>
  <header class="site-header">
    <div class="wrap">
      <a class="brand" :href="home"><img src="/logo.svg" alt="" width="36" height="36" />CourseCraft</a>
      <nav>
        <a class="wide" :href="`${home}#how`">{{ t.nav.how }}</a>
        <a class="wide" :href="`${home}#publish`">{{ t.nav.publish }}</a>
        <a class="wide" :href="`${home}#questions`">{{ t.nav.questions }}</a>
        <a :href="REPO">{{ t.nav.source }}</a>
      </nav>
      <nav class="languages" :aria-label="t.nav.language">
        <a v-for="(l, key) in LOCALES" :key="key" :href="l.path" :hreflang="l.lang" :lang="l.lang"
          :aria-label="l.label" :aria-current="key === localeIndex ? 'true' : undefined">{{ l.lang }}</a>
      </nav>
    </div>
  </header>
</template>

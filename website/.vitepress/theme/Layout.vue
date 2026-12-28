<script setup lang="ts">
import { useData } from 'vitepress'
import { defineAsyncComponent } from 'vue'
import { useContent } from '../content'
import Landing from './Landing.vue'
import SiteFooter from './SiteFooter.vue'
import SiteHeader from './SiteHeader.vue'

// Loaded on its own page only: it carries the list of every release.
const Download = defineAsyncComponent(() => import('./Download.vue'))
const Features = defineAsyncComponent(() => import('./Features.vue'))

const { page, frontmatter } = useData()
const t = useContent()
</script>

<template>
  <a class="skip" href="#content">{{ t.skip }}</a>
  <SiteHeader />
  <main id="content" tabindex="-1">
    <section v-if="page.isNotFound" class="missing wrap">
      <h1>{{ t.notFound.title }}</h1>
      <p>{{ t.notFound.text }}</p>
      <a class="button" href="/">{{ t.notFound.home }}</a>
    </section>
    <Landing v-else-if="frontmatter.layout === 'landing'" />
    <Download v-else-if="frontmatter.layout === 'download'" />
    <Features v-else-if="frontmatter.layout === 'features'" />
    <Content v-else class="wrap" />
  </main>
  <SiteFooter />
</template>

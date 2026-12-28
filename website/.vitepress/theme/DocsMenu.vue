<script setup lang="ts">
import { DOCS } from '../docs'

defineProps<{ path: string }>()
</script>

<template>
  <nav class="docs-menu" aria-label="Documentation">
    <section v-for="group in DOCS" :key="group.title">
      <h2>{{ group.title }}</h2>
      <ul>
        <li v-for="p in group.pages" :key="p.path">
          <a :href="p.path" :aria-current="p.path === path ? 'page' : undefined">{{ p.title }}</a>
        </li>
      </ul>
    </section>
  </nav>
</template>

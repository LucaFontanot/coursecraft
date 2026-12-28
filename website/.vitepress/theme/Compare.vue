<script setup lang="ts">
import { computed } from 'vue'
import { useFeatures } from '../content/features'
import { COMPARE, type Verdict } from '../content/features/compare'
import { data as latest } from '../latest.data'
import { REPO } from '../site'
import { isComing } from './coming'

const f = useFeatures()

const groups = computed(() => Object.entries(COMPARE).map(([id, rows]) => {
  const names: { title: string; rows: Record<string, string> } = f.value.compare.groups[id as keyof typeof COMPARE]
  return {
    id,
    title: names.title,
    rows: Object.entries(rows).map(([key, r]) => ({ key, name: names.rows[key], verdicts: r.verdicts, coming: isComing(r.since, latest) })),
  }
}))
/** How much of the mark is filled. */
const FILL: Record<Verdict, number> = { yes: 1, most: 0.75, some: 0.4, no: 0, unknown: 0 }
</script>

<template>
  <section id="compare" class="compare">
    <div class="wrap">
      <header>
        <h2>{{ f.compare.title }}</h2>
        <p>{{ f.compare.text }}</p>
      </header>
      <table>
        <thead>
          <tr>
            <th scope="col">{{ f.compare.feature }}</th>
            <th v-for="c in f.compare.columns" :key="c" scope="col">{{ c }}</th>
          </tr>
        </thead>
        <tbody v-for="g in groups" :key="g.id">
          <tr class="group"><th colspan="5" scope="rowgroup">{{ g.title }}</th></tr>
          <tr v-for="r in g.rows" :key="r.key">
            <th scope="row">{{ r.name }}</th>
            <td v-for="(v, i) in r.verdicts" :key="i" :class="v" :data-column="f.compare.columns[i]">
              <span class="verdict"><i v-if="v !== 'unknown'" :style="{ '--fill': i === 0 && r.coming ? 0 : FILL[v] }" />{{ i === 0 && r.coming ? f.coming : f.compare.verdicts[v] }}</span>
            </td>
          </tr>
        </tbody>
      </table>
      <p class="note">{{ f.compare.note }} <a :href="`${REPO}/issues`">{{ f.compare.correct }}</a></p>
    </div>
  </section>
</template>

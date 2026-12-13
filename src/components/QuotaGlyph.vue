<script setup lang="ts">
import { computed } from "vue";
import codexGlyph from "../assets/glyphs/codex.png";
import antigravityGlyph from "../assets/glyphs/antigravity.png";
import SourceIcon from "./SourceIcon.vue";

const props = defineProps<{
  source: string;
}>();

const maskUrl = computed(() => {
  if (props.source === "codex") return codexGlyph;
  if (props.source === "antigravity") return antigravityGlyph;
  return null;
});
</script>

<template>
  <span class="quota-glyph" aria-hidden="true">
    <span
      v-if="maskUrl"
      class="quota-glyph-mask"
      :style="{ '--glyph-url': `url(${maskUrl})` }"
    />
    <SourceIcon v-else class="quota-glyph-fallback" :source="source" />
  </span>
</template>

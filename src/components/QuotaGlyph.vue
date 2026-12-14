<script setup lang="ts">
import { computed } from "vue";
import codexGlyph from "../assets/glyphs/codex.png";
import antigravityGlyph from "../assets/glyphs/antigravity.png";
import kimiCodeGlyph from "../assets/glyphs/kimi-code.png";
import workBuddyGlyph from "../assets/glyphs/workbuddy.png";
import qoderLogo from "../assets/sources/qoder.png";
import claudeLogo from "../assets/sources/claude.png";
import cursorLogo from "../assets/sources/cursor.png";
import windsurfLogo from "../assets/sources/windsurf.png";
import geminiCliGlyph from "../assets/glyphs/gemini-cli.png";
import copilotLogo from "../assets/sources/copilot.png";
import opencodeGlyph from "../assets/glyphs/opencode.png";
import piLogo from "../assets/sources/pi.png";
import SourceIcon from "./SourceIcon.vue";

const props = defineProps<{
  source: string;
}>();

const GLYPH_MASKS: Record<string, string> = {
  codex: codexGlyph,
  antigravity: antigravityGlyph,
  "kimi-code": kimiCodeGlyph,
  workbuddy: workBuddyGlyph,
  qoder: qoderLogo,
  claude: claudeLogo,
  cursor: cursorLogo,
  windsurf: windsurfLogo,
  "gemini-cli": geminiCliGlyph,
  copilot: copilotLogo,
  opencode: opencodeGlyph,
  pi: piLogo,
};

const maskUrl = computed(() => GLYPH_MASKS[props.source] ?? null);
</script>

<template>
  <span class="quota-glyph" :class="`glyph-${source}`" aria-hidden="true">
    <span
      v-if="maskUrl"
      class="quota-glyph-mask"
      :style="{ '--glyph-url': `url(${maskUrl})` }"
    />
    <SourceIcon v-else class="quota-glyph-fallback" :source="source" />
  </span>
</template>

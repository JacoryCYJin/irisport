<script setup lang="ts">
import { computed } from "vue";
import chatGptLogo from "../assets/sources/chatgpt.png";
import kimiCodeLogo from "../assets/sources/kimi-code.png";
import workBuddyLogo from "../assets/sources/workbuddy.png";
import antigravityLogo from "../assets/sources/antigravity.png";
import qoderLogo from "../assets/sources/qoder.png";
import claudeLogo from "../assets/sources/claude.png";
import cursorLogo from "../assets/sources/cursor.png";
import windsurfLogo from "../assets/sources/windsurf.png";
import geminiCliLogo from "../assets/sources/gemini-cli.png";
import copilotLogo from "../assets/sources/copilot.png";
import opencodeLogo from "../assets/sources/opencode.png";
import piLogo from "../assets/sources/pi.png";

const props = defineProps<{
  source: string;
}>();

const SOURCE_LOGOS: Record<string, string> = {
  codex: chatGptLogo,
  "kimi-code": kimiCodeLogo,
  workbuddy: workBuddyLogo,
  antigravity: antigravityLogo,
  qoder: qoderLogo,
  claude: claudeLogo,
  cursor: cursorLogo,
  windsurf: windsurfLogo,
  "gemini-cli": geminiCliLogo,
  copilot: copilotLogo,
  opencode: opencodeLogo,
  pi: piLogo,
};

const logo = computed(() => SOURCE_LOGOS[props.source] ?? chatGptLogo);
</script>

<template>
  <span class="source-icon" :class="`source-${source}`" aria-hidden="true">
    <img :src="logo" alt="" />
  </span>
</template>

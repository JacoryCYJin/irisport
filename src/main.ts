import { createApp } from "vue";
import App from "./App.vue";
import Settings from "./Settings.vue";
import { applyDocumentTheme } from "./lib/api";
import "./styles/tokens.css";
import "./styles/panel.css";
import "./styles/settings.css";

applyDocumentTheme("system");

const view = new URLSearchParams(window.location.search).get("view");

if (view === "settings") {
  document.body.classList.add("settings-window");
  createApp(Settings).mount("#app");
} else {
  createApp(App).mount("#app");
}

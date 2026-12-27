import { createApp } from "vue";
import "@xterm/xterm/css/xterm.css";
import "./style.css";
import tokens from "../../ShellMind-MVP/05-Spec/tokens.json";
import App from "./App.vue";
for (const [k, v] of Object.entries(tokens.colors))
  document.documentElement.style.setProperty("--" + k, v);
createApp(App).mount("#app");

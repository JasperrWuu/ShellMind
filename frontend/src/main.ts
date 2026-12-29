import { invoke } from "@tauri-apps/api/core";
import { setDoubleClickTime } from "./keys";
import { createApp } from "vue";
import "@xterm/xterm/css/xterm.css";
import "./style.css";
import { installAppearance, restoreAppearance } from "./appearance";
import App from "./App.vue";
invoke<number>("double_click_time")
  .then(setDoubleClickTime)
  .catch(() => {});
restoreAppearance().then(() => {
  installAppearance();
  createApp(App).mount("#app");
});

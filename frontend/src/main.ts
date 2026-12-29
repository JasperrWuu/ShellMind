import { createApp } from "vue";
import "@xterm/xterm/css/xterm.css";
import "./style.css";
import { installAppearance, restoreAppearance } from "./appearance";
import App from "./App.vue";
restoreAppearance().then(() => {
  installAppearance();
  createApp(App).mount("#app");
});

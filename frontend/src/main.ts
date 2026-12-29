import { createApp } from "vue";
import "@xterm/xterm/css/xterm.css";
import "./style.css";
import { installAppearance } from "./appearance";
import App from "./App.vue";
installAppearance();
createApp(App).mount("#app");

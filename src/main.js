import { createApp } from "vue";
import { createPinia } from "pinia";
import "./assets/globals.css";
import App from "./app/layout.vue";
import router from "./router/index.js";

createApp(App).use(createPinia()).use(router).mount("#app");

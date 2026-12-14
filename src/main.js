import { createApp } from 'vue';
import { createPinia } from 'pinia';
import App from './App.vue';
import router from './router/index.js';
// ponytail: single globals.css source (md5 identik dgn src/app/globals.css); jangan import keduanya.
import './assets/globals.css';

createApp(App).use(createPinia()).use(router).mount('#app');

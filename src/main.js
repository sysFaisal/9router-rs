import { createApp } from 'vue';
import { createPinia } from 'pinia';
import App from './App.vue';
import router from './router/index.js';
// ponytail: single globals.css source (md5 identik dgn src/app/globals.css); jangan import keduanya.
import './assets/globals.css';

createApp(App).use(createPinia()).use(router).mount('#app');

// ponytail: tidak ada preload semua halaman. Preload lama mengunduh ~571KB gzip seluruh chunk saat idle, termasuk Usage/ECharts 205KB yang sering tidak dibuka; asal 0.5.123 hanya memuat chunk halaman aktif. Klik menu membayar satu chunk halaman itu saja dan aset berhash ter-cache immutable sesudahnya. Upgrade path: prefetch saat hover sidebar bila klik pertama terasa lambat di jaringan lambat.

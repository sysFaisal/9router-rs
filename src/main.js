import { createApp } from 'vue';
import { createPinia } from 'pinia';
import App from './App.vue';
import router from './router/index.js';
// ponytail: single globals.css source (md5 identik dgn src/app/globals.css); jangan import keduanya.
import './assets/globals.css';

createApp(App).use(createPinia()).use(router).mount('#app');

// ponytail: preload chunk halaman saat idle (meniru asal 0.5.123 requestIdleCallback) agar klik pertama instan, terutama usage 203KB gzip. Specifier WAJIB literal: variabel tidak dianalisis Vite, browser meminta URL .vue mentah dan dapat index.html fallback. Upgrade path: hover-prefetch bila idle preload terasa boros bandwidth.
const preloadPages = () => {
  const swallow = (p) => { if (p && p.catch) p.catch(() => {}); };
  swallow(import('./app/landing/page.vue'));
  swallow(import('./app/login/page.vue'));
  swallow(import('./app/callback/page.vue'));
  swallow(import('./app/(dashboard)/layout.vue'));
  swallow(import('./app/(dashboard)/dashboard/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/providers/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/providers/new/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/providers/[id]/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/usage/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/combos/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/console-log/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/basic-chat/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/endpoint/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/quota/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/token-saver/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/translator/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/proxy-pools/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/cli-tools/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/cli-tools/[toolId]/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/media-providers/web/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/media-providers/combo/[id]/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/media-providers/[kind]/[id]/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/media-providers/[kind]/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/mitm/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/pxpipe/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/skills/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/profile/page.vue'));
  swallow(import('./app/(dashboard)/dashboard/settings/pricing/page.vue'));
};
if ('requestIdleCallback' in window) requestIdleCallback(preloadPages, { timeout: 3000 });
else setTimeout(preloadPages, 1500);

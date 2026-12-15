import { createRouter, createWebHistory } from 'vue-router';

// Fase 0: lazy imports point at existing mirror stubs under src/app/... .
// Settings has no page.vue stub (only settings/pricing/) — reuse that stub.
const routes = [
  { path: '/', name: 'landing', component: () => import('../app/landing/page.vue') },
  { path: '/landing', redirect: '/' },
  { path: '/login', name: 'login', component: () => import('../app/login/page.vue') },
  { path: '/callback', name: 'callback', component: () => import('../app/callback/page.vue') },
  {
    path: '/dashboard',
    component: () => import('../app/(dashboard)/layout.vue'),
    children: [
      {
        path: '',
        name: 'dashboard-overview',
        component: () => import('../app/(dashboard)/dashboard/page.vue'),
      },
      {
        path: 'providers',
        name: 'dashboard-providers',
        component: () => import('../app/(dashboard)/dashboard/providers/page.vue'),
      },
      {
        path: 'providers/new',
        name: 'dashboard-providers-new',
        component: () => import('../app/(dashboard)/dashboard/providers/new/page.vue'),
      },
      {
        path: 'providers/:id',
        name: 'dashboard-providers-detail',
        component: () => import('../app/(dashboard)/dashboard/providers/[id]/page.vue'),
      },
      {
        path: 'usage',
        name: 'dashboard-usage',
        component: () => import('../app/(dashboard)/dashboard/usage/page.vue'),
      },
      {
        path: 'combos',
        name: 'dashboard-combos',
        component: () => import('../app/(dashboard)/dashboard/combos/page.vue'),
      },
      {
        path: 'console-log',
        name: 'dashboard-console-log',
        component: () => import('../app/(dashboard)/dashboard/console-log/page.vue'),
      },
      {
        path: 'basic-chat',
        name: 'dashboard-basic-chat',
        component: () => import('../app/(dashboard)/dashboard/basic-chat/page.vue'),
      },
      {
        path: 'endpoint',
        name: 'dashboard-endpoint',
        component: () => import('../app/(dashboard)/dashboard/endpoint/page.vue'),
      },
      {
        path: 'quota',
        name: 'dashboard-quota',
        component: () => import('../app/(dashboard)/dashboard/quota/page.vue'),
      },
      {
        path: 'token-saver',
        name: 'dashboard-token-saver',
        component: () => import('../app/(dashboard)/dashboard/token-saver/page.vue'),
      },
      {
        path: 'translator',
        name: 'dashboard-translator',
        component: () => import('../app/(dashboard)/dashboard/translator/page.vue'),
      },
      {
        path: 'proxy-pools',
        name: 'dashboard-proxy-pools',
        component: () => import('../app/(dashboard)/dashboard/proxy-pools/page.vue'),
      },
      {
        path: 'cli-tools',
        name: 'dashboard-cli-tools',
        component: () => import('../app/(dashboard)/dashboard/cli-tools/page.vue'),
      },
      {
        path: 'cli-tools/:toolId',
        name: 'dashboard-cli-tools-detail',
        component: () => import('../app/(dashboard)/dashboard/cli-tools/[toolId]/page.vue'),
      },
      {
        path: 'media-providers',
        redirect: '/dashboard/media-providers/web',
      },
      {
        path: 'media-providers/web',
        name: 'dashboard-media-providers-web',
        component: () => import('../app/(dashboard)/dashboard/media-providers/web/page.vue'),
      },
      {
        path: 'media-providers/combo/:id',
        name: 'dashboard-media-providers-combo-detail',
        component: () => import('../app/(dashboard)/dashboard/media-providers/combo/[id]/page.vue'),
      },
      {
        path: 'media-providers/:kind/:id',
        name: 'dashboard-media-providers-detail',
        component: () => import('../app/(dashboard)/dashboard/media-providers/[kind]/[id]/page.vue'),
      },
      {
        path: 'media-providers/:kind',
        name: 'dashboard-media-providers-kind',
        component: () => import('../app/(dashboard)/dashboard/media-providers/[kind]/page.vue'),
      },
      {
        path: 'mitm',
        name: 'dashboard-mitm',
        component: () => import('../app/(dashboard)/dashboard/mitm/page.vue'),
      },
      {
        path: 'pxpipe',
        name: 'dashboard-pxpipe',
        component: () => import('../app/(dashboard)/dashboard/pxpipe/page.vue'),
      },
      {
        path: 'skills',
        name: 'dashboard-skills',
        component: () => import('../app/(dashboard)/dashboard/skills/page.vue'),
      },
      {
        path: 'profile',
        name: 'dashboard-profile',
        component: () => import('../app/(dashboard)/dashboard/profile/page.vue'),
      },
      {
        path: 'settings',
        name: 'dashboard-settings',
        component: () => import('../app/(dashboard)/dashboard/settings/pricing/page.vue'),
      },
      {
        path: 'settings/pricing',
        name: 'dashboard-settings-pricing',
        component: () => import('../app/(dashboard)/dashboard/settings/pricing/page.vue'),
      },
    ],
  },
];

const router = createRouter({
  history: createWebHistory(),
  routes,
});

// ponytail: guard login 1:1 perilaku asal (307 ke /login): route dashboard
// wajib terautentikasi bila requireLogin=true. Status dibaca dari
// GET /api/auth/status (cookie same-origin); gagal jaringan dibiarkan
// lanjut agar halaman menampilkan error server apa adanya.
// Klik menu terasa delay bila guard mem-fetch ulang di setiap navigasi:
// promise status disimpan sekali per muat halaman (login/logout memuat
// ulang halaman penuh, jadi sesi selalu segar). Upgrade path: invalidasi
// eksplisit bila login/logout menjadi client-side tanpa reload.
let authStatusPromise = null;
function getAuthStatus() {
  if (!authStatusPromise) {
    authStatusPromise = (async () => {
      try {
        const res = await fetch('/api/auth/status');
        if (!res.ok) return null;
        return await res.json();
      } catch {
        return null;
      }
    })();
  }
  return authStatusPromise;
}
router.beforeEach(async (to) => {
  if (!to.path.startsWith('/dashboard')) return true;
  const data = await getAuthStatus();
  if (data && data.requireLogin === true && data.authenticated !== true) {
    return { path: '/login' };
  }
  return true;
});

export default router;

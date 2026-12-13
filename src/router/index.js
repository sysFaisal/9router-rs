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
        path: 'settings',
        name: 'dashboard-settings',
        component: () => import('../app/(dashboard)/dashboard/settings/pricing/page.vue'),
      },
    ],
  },
];

export default createRouter({
  history: createWebHistory(),
  routes,
});

import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";
import { fileURLToPath, URL } from "node:url";

export default defineConfig({
  // ponytail: output Vue ke vue-dist/ agar tidak tabrakan dengan crates/frontend/dist (Leptos, branch main).
  build: { outDir: "vue-dist", emptyOutDir: true },
  plugins: [vue(), tailwindcss()],
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
    },
  },
  server: {
    port: 5173,
    proxy: {
      "/api": "http://localhost:20228",
      "/v1": "http://localhost:20228",
    },
  },
});

import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";
import { fileURLToPath, URL } from "node:url";
import { readdir, readFile, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { brotliCompressSync, constants as zlibConstants, gzipSync } from "node:zlib";

const PRECOMPRESS_EXTS = new Set([".js", ".css", ".html", ".svg", ".json"]);

async function walkFiles(dir) {
  const out = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...(await walkFiles(full)));
    else if (entry.isFile()) out.push(full);
  }
  return out;
}

function precompressAssets(outDir = "vue-dist") {
  return {
    name: "precompress-assets",
    async closeBundle() {
      const files = await walkFiles(outDir).catch(() => []);
      await Promise.all(
        files.map(async (file) => {
          if (!PRECOMPRESS_EXTS.has(path.extname(file).toLowerCase())) return;
          const info = await stat(file);
          if (info.size < 256) return;
          const raw = await readFile(file);
          const br = brotliCompressSync(raw, {
            params: { [zlibConstants.BROTLI_PARAM_QUALITY]: 11 },
          });
          if (br.length < raw.length) await writeFile(`${file}.br`, br);
          const gz = gzipSync(raw, { level: 9 });
          if (gz.length < raw.length) await writeFile(`${file}.gz`, gz);
        }),
      );
    },
  };
}

export default defineConfig({
  // ponytail: output Vue ke vue-dist/ (dibaca proxy.rs saat startup).
  build: {
    outDir: "vue-dist",
    emptyOutDir: true,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (
            id.includes("node_modules/echarts") ||
            id.includes("node_modules/zrender") ||
            id.includes("node_modules/vue-echarts")
          ) {
            return "echarts";
          }
        },
      },
    },
  },
  plugins: [vue(), tailwindcss(), precompressAssets("vue-dist")],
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

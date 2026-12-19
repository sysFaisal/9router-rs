// Regenerate tests/harness/fixtures/registry.json from the 9router registry
// sources. Run when providers are added/removed upstream:
//   node tests/harness/gen-registry-fixture.mjs [/path/to/9router]
// ../.. from here is the 9router-rs repo root; 9router defaults to ../../9router.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const nineRouter = process.argv[2] || join(here, "..", "..", "..", "9router");
const regDir = join(nineRouter, "open-sse", "providers", "registry");
const files = readdirSync(regDir)
  .filter((f) => f.endsWith(".js") && f !== "index.js")
  .sort();

const entries = files.map((file) => {
  const src = readFileSync(join(regDir, file), "utf8");
  const id = src.match(/^\s*id:\s*"([^"]+)"/m)?.[1] ?? null;
  const alias = src.match(/^\s*alias:\s*"([^"]+)"/m)?.[1] ?? null;
  const modelsBlock = src.match(/^\s*models:\s*\[([\s\S]*?)^\s*\]/m)?.[1] ?? null;
  const models = modelsBlock
    ? [...modelsBlock.matchAll(/\{[^{}]*\}/g)].map((m) => {
        const obj = m[0];
        return {
          id: obj.match(/id:\s*"([^"]+)"/)?.[1] ?? null,
          kind: obj.match(/kind:\s*"([^"]+)"/)?.[1] ?? null,
        };
      })
    : null;
  const kindsBlock = src.match(/^\s*serviceKinds:\s*\[([^\]]*)\]/m)?.[1] ?? "";
  const serviceKinds = [...kindsBlock.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  const hidden = /^\s*hidden:\s*true/m.test(src);
  return { file, id, alias, hidden, models, serviceKinds };
});

if (entries.some((e) => !e.id)) {
  console.error("entries without id:", entries.filter((e) => !e.id).map((e) => e.file));
  process.exit(1);
}

writeFileSync(
  join(here, "fixtures", "registry.json"),
  JSON.stringify(
    {
      source:
        "9router open-sse/providers/registry/*.js (id/alias/models/serviceKinds, extracted by tests/harness/gen-registry-fixture.mjs)",
      count: entries.length,
      entries,
    },
    null,
    2,
  ),
);
console.log(`wrote ${entries.length} registry entries`);

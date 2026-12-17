<script setup>
import { computed, ref } from "vue";

const props = defineProps({
  content: { type: String, default: "" },
  isError: { type: Boolean, default: false },
});

const copiedBlockIdx = ref(-1);

function copyCode(code, idx) {
  navigator.clipboard?.writeText(code).catch(() => {});
  copiedBlockIdx.value = idx;
  setTimeout(() => {
    if (copiedBlockIdx.value === idx) copiedBlockIdx.value = -1;
  }, 1500);
}

function safeHref(raw) {
  const trimmed = String(raw || "").trim();
  if (/^(https?:\/\/|mailto:)/i.test(trimmed)) return trimmed;
  return "";
}

function parseInline(text) {
  const tokens = [];
  const str = String(text || "");
  let i = 0;
  const pushText = (value) => {
    if (!value) return;
    const prev = tokens[tokens.length - 1];
    if (prev && prev.type === "text") prev.text += value;
    else tokens.push({ type: "text", text: value });
  };

  const pattern = /(`[^`\n]+`|\*\*[^*\n]+?\*\*|__[^_\n]+?__|~~[^~\n]+?~~|\*[^*\n]+?\*|\[([^\]\n]+)\]\(([^)\s]+)\))/g;
  let lastIndex = 0;
  let match;
  while ((match = pattern.exec(str)) !== null) {
    if (match.index > lastIndex) {
      pushText(str.slice(lastIndex, match.index));
    }
    const raw = match[0];
    if (raw.startsWith("`") && raw.endsWith("`")) {
      tokens.push({ type: "code", text: raw.slice(1, -1) });
    } else if ((raw.startsWith("**") && raw.endsWith("**")) || (raw.startsWith("__") && raw.endsWith("__"))) {
      tokens.push({ type: "bold", children: parseInlineSimple(raw.slice(2, -2)) });
    } else if (raw.startsWith("~~") && raw.endsWith("~~")) {
      tokens.push({ type: "strike", text: raw.slice(2, -2) });
    } else if (raw.startsWith("*") && raw.endsWith("*")) {
      tokens.push({ type: "italic", text: raw.slice(1, -1) });
    } else if (raw.startsWith("[")) {
      const label = match[2] || "";
      const href = safeHref(match[3]);
      if (href) tokens.push({ type: "link", text: label, href });
      else pushText(raw);
    } else {
      pushText(raw);
    }
    lastIndex = pattern.lastIndex;
    i = lastIndex;
  }
  if (i < str.length) {
    pushText(str.slice(i));
  }
  return tokens;
}

function parseInlineSimple(text) {
  const parts = String(text || "").split(/(`[^`\n]+`)/g);
  return parts
    .filter(Boolean)
    .map((p) => (p.startsWith("`") && p.endsWith("`") ? { type: "code", text: p.slice(1, -1) } : { type: "text", text: p }));
}

function parseBlocks(markdown) {
  const lines = String(markdown || "").replace(/\r\n/g, "\n").split("\n");
  const blocks = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // Fenced code block
    const fenceMatch = line.match(/^```([\w.+-]*)\s*$/);
    if (fenceMatch) {
      const lang = fenceMatch[1] || "";
      const codeLines = [];
      i += 1;
      while (i < lines.length && !/^```\s*$/.test(lines[i])) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) i += 1;
      blocks.push({ type: "code", lang, text: codeLines.join("\n") });
      continue;
    }

    if (!line.trim()) {
      i += 1;
      continue;
    }

    if (/^\s*([-*_])\s*\1\s*\1[\s\-*_]*$/.test(line)) {
      blocks.push({ type: "hr" });
      i += 1;
      continue;
    }

    const headingMatch = line.match(/^(#{1,4})\s+(.+)$/);
    if (headingMatch) {
      blocks.push({
        type: "heading",
        level: headingMatch[1].length,
        inlines: parseInline(headingMatch[2].trim()),
      });
      i += 1;
      continue;
    }

    if (/^\s*>\s?/.test(line)) {
      const quoteLines = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) {
        quoteLines.push(lines[i].replace(/^\s*>\s?/, ""));
        i += 1;
      }
      blocks.push({ type: "quote", inlines: parseInline(quoteLines.join(" ")) });
      continue;
    }

    if (/^\s*[-*•]\s+/.test(line)) {
      const items = [];
      while (i < lines.length && /^\s*[-*•]\s+/.test(lines[i])) {
        let itemText = lines[i].replace(/^\s*[-*•]\s+/, "");
        i += 1;
        while (
          i < lines.length &&
          lines[i].trim() !== "" &&
          !/^\s*([-*•]|\d+[.)]|#{1,4}\s|```|>)/.test(lines[i])
        ) {
          itemText += ` ${lines[i].trim()}`;
          i += 1;
        }
        items.push(parseInline(itemText));
      }
      blocks.push({ type: "ul", items });
      continue;
    }

    if (/^\s*\d+[.)]\s+/.test(line)) {
      const items = [];
      while (i < lines.length && /^\s*\d+[.)]\s+/.test(lines[i])) {
        let itemText = lines[i].replace(/^\s*\d+[.)]\s+/, "");
        i += 1;
        while (
          i < lines.length &&
          lines[i].trim() !== "" &&
          !/^\s*([-*•]|\d+[.)]|#{1,4}\s|```|>)/.test(lines[i])
        ) {
          itemText += ` ${lines[i].trim()}`;
          i += 1;
        }
        items.push(parseInline(itemText));
      }
      blocks.push({ type: "ol", items });
      continue;
    }

    const paraLines = [];
    while (
      i < lines.length &&
      lines[i].trim() !== "" &&
      !/^```/.test(lines[i]) &&
      !/^(#{1,4})\s+/.test(lines[i]) &&
      !/^\s*([-*•]|\d+[.)])\s+/.test(lines[i]) &&
      !/^\s*>\s?/.test(lines[i]) &&
      !/^\s*([-*_])\s*\1\s*\1[\s\-*_]*$/.test(lines[i])
    ) {
      paraLines.push(lines[i]);
      i += 1;
    }
    blocks.push({ type: "paragraph", inlines: parseInline(paraLines.join("\n")) });
  }

  return blocks;
}

const blocks = computed(() => parseBlocks(props.content));
</script>

<template>
  <div :class="['w-full space-y-3 text-[14px] leading-[1.65]', isError ? 'rounded-xl border border-red-500/35 bg-red-500/10 px-3.5 py-2.5 text-red-200' : 'text-text-main/85']">
    <template v-for="(block, bIdx) in blocks" :key="bIdx">
      <div v-if="block.type === 'code'" class="overflow-hidden rounded-xl border border-border/80 bg-surface-2">
        <div class="flex items-center justify-between border-b border-border/50 px-3 py-1.5 text-[11px] text-text-muted">
          <span class="font-mono">{{ block.lang || "code" }}</span>
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] transition hover:bg-surface-3 hover:text-text-main"
            @click="copyCode(block.text, bIdx)"
          >
            <span class="material-symbols-outlined" style="font-size: 13px">{{ copiedBlockIdx === bIdx ? "check" : "content_copy" }}</span>
            <span>{{ copiedBlockIdx === bIdx ? "Copied" : "Copy" }}</span>
          </button>
        </div>
        <pre class="overflow-x-auto p-3 font-mono text-[12.5px] leading-relaxed text-text-main/85 custom-scrollbar"><code>{{ block.text }}</code></pre>
      </div>

      <hr v-else-if="block.type === 'hr'" class="my-3 border-border/60" />

      <component
        :is="`h${Math.min(4, Math.max(1, block.level))}`"
        v-else-if="block.type === 'heading'"
        :class="[
          'font-semibold tracking-tight text-text-main/95',
          block.level === 1 ? 'text-lg pt-1' : block.level === 2 ? 'text-base pt-1' : 'text-[14.5px] pt-0.5',
        ]"
      >
        <template v-for="(tok, tIdx) in block.inlines" :key="tIdx">
          <code v-if="tok.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em]">{{ tok.text }}</code>
          <strong v-else-if="tok.type === 'bold'" class="font-semibold">
            <template v-for="(sub, sIdx) in tok.children" :key="sIdx">
              <code v-if="sub.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em]">{{ sub.text }}</code>
              <template v-else>{{ sub.text }}</template>
            </template>
          </strong>
          <em v-else-if="tok.type === 'italic'">{{ tok.text }}</em>
          <a v-else-if="tok.type === 'link'" :href="tok.href" target="_blank" rel="noreferrer" class="text-primary underline underline-offset-2 hover:opacity-85">{{ tok.text }}</a>
          <template v-else>{{ tok.text }}</template>
        </template>
      </component>

      <blockquote v-else-if="block.type === 'quote'" class="border-l-2 border-primary/50 pl-3 text-text-muted">
        <template v-for="(tok, tIdx) in block.inlines" :key="tIdx">
          <code v-if="tok.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em] text-text-main">{{ tok.text }}</code>
          <strong v-else-if="tok.type === 'bold'" class="font-semibold text-text-main">
            <template v-for="(sub, sIdx) in tok.children" :key="sIdx">{{ sub.text }}</template>
          </strong>
          <em v-else-if="tok.type === 'italic'">{{ tok.text }}</em>
          <a v-else-if="tok.type === 'link'" :href="tok.href" target="_blank" rel="noreferrer" class="text-primary underline underline-offset-2">{{ tok.text }}</a>
          <template v-else>{{ tok.text }}</template>
        </template>
      </blockquote>

      <ul v-else-if="block.type === 'ul'" class="list-disc space-y-2 pl-5 marker:text-text-muted">
        <li v-for="(item, iIdx) in block.items" :key="iIdx" class="pl-1">
          <template v-for="(tok, tIdx) in item" :key="tIdx">
            <code v-if="tok.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em]">{{ tok.text }}</code>
            <strong v-else-if="tok.type === 'bold'" class="font-semibold text-text-main">
              <template v-for="(sub, sIdx) in tok.children" :key="sIdx">
                <code v-if="sub.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em]">{{ sub.text }}</code>
                <template v-else>{{ sub.text }}</template>
              </template>
            </strong>
            <em v-else-if="tok.type === 'italic'">{{ tok.text }}</em>
            <del v-else-if="tok.type === 'strike'" class="text-text-muted">{{ tok.text }}</del>
            <a v-else-if="tok.type === 'link'" :href="tok.href" target="_blank" rel="noreferrer" class="text-primary underline underline-offset-2 hover:opacity-85">{{ tok.text }}</a>
            <template v-else>{{ tok.text }}</template>
          </template>
        </li>
      </ul>

      <ol v-else-if="block.type === 'ol'" class="list-decimal space-y-2 pl-5 marker:text-text-muted">
        <li v-for="(item, iIdx) in block.items" :key="iIdx" class="pl-1">
          <template v-for="(tok, tIdx) in item" :key="tIdx">
            <code v-if="tok.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em]">{{ tok.text }}</code>
            <strong v-else-if="tok.type === 'bold'" class="font-semibold text-text-main">
              <template v-for="(sub, sIdx) in tok.children" :key="sIdx">
                <code v-if="sub.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em]">{{ sub.text }}</code>
                <template v-else>{{ sub.text }}</template>
              </template>
            </strong>
            <em v-else-if="tok.type === 'italic'">{{ tok.text }}</em>
            <del v-else-if="tok.type === 'strike'" class="text-text-muted">{{ tok.text }}</del>
            <a v-else-if="tok.type === 'link'" :href="tok.href" target="_blank" rel="noreferrer" class="text-primary underline underline-offset-2 hover:opacity-85">{{ tok.text }}</a>
            <template v-else>{{ tok.text }}</template>
          </template>
        </li>
      </ol>

      <p v-else class="whitespace-pre-wrap break-words">
        <template v-for="(tok, tIdx) in block.inlines" :key="tIdx">
          <code v-if="tok.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em]">{{ tok.text }}</code>
          <strong v-else-if="tok.type === 'bold'" class="font-semibold text-text-main">
            <template v-for="(sub, sIdx) in tok.children" :key="sIdx">
              <code v-if="sub.type === 'code'" class="rounded-md border border-border/60 bg-surface-2 px-1.5 py-0.5 font-mono text-[0.86em]">{{ sub.text }}</code>
              <template v-else>{{ sub.text }}</template>
            </template>
          </strong>
          <em v-else-if="tok.type === 'italic'">{{ tok.text }}</em>
          <del v-else-if="tok.type === 'strike'" class="text-text-muted">{{ tok.text }}</del>
          <a v-else-if="tok.type === 'link'" :href="tok.href" target="_blank" rel="noreferrer" class="text-primary underline underline-offset-2 hover:opacity-85">{{ tok.text }}</a>
          <template v-else>{{ tok.text }}</template>
        </template>
      </p>
    </template>
  </div>
</template>

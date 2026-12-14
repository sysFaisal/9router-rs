<template>
<div class="p-6 space-y-6">
  <!-- ponytail: port dari 9router token-saver/TokenSaverClient.js -->
  <Card id="rtk">
    <div class="flex items-center justify-between mb-2">
      <h3 class="text-lg font-semibold flex items-center gap-2">
        <span class="material-symbols-outlined text-primary">bolt</span>
        Token Saver RTK
      </h3>
      <Toggle disabled />
    </div>
    <div class="px-2 pb-3 text-sm text-text-muted">
      <p>Compress tool output <a
        href="https://github.com/rtk-ai/rtk"
        target="_blank"
        rel="noreferrer"
        class="text-xs font-normal text-primary underline hover:opacity-80"
      >
        (RTK)
      </a></p>
      <p>git/grep/ls/tree/logs → 60-90% fewer input tokens</p>
    </div>
  </Card>

  <Card id="headroom">
    <div class="flex items-center justify-between mb-2">
      <h3 class="text-lg font-semibold flex items-center gap-2">
        <span class="material-symbols-outlined text-primary">headphones</span>
        Headroom
      </h3>
      <Toggle disabled />
    </div>
    <div class="px-2 pb-3 text-xs text-text-muted">
      <p>Compress prompts via /v1/compress before routing to the model</p>
    </div>
  </Card>

  <div class="flex items-center justify-between py-4 gap-4 flex-wrap">
    <div>
      <p class="font-medium">
        Compress context
        <a
          href="https://github.com/chopratejas/headroom"
          target="_blank"
          rel="noreferrer"
          class="text-xs font-normal text-primary underline hover:opacity-80"
        >
          (Headroom)
        </a>
      </p>
      <span class="text-xs px-2 py-0.5 rounded text-text-muted">—</span>
    </div>
    <Toggle disabled />
  </div>

  <!-- ponytail: asal React token-saver/TokenSaverClient.js headroomStatus.installed && (...) adalah div biasa, bukan prop Card; Card.vue tidak punya prop installed — atribut JSX dibuang, visual sama -->
  <Card
    class="mb-3 ml-1 pl-3 pb-4 border-l-2 border-border"
  >
    <div class="flex items-center gap-2 flex-wrap">
      <span class="text-xs text-text-muted">
        Compression extras
        : —
      </span>
    </div>
  </Card>

  <Card>
    <div class="flex items-center justify-between mb-2">
      <h3 class="text-lg font-semibold flex items-center gap-2">
        <span class="material-symbols-outlined text-primary">sensitivity_high</span>
        Caveman
      </h3>
      <Toggle disabled />
    </div>
    <div class="px-2 pb-3 text-xs text-text-muted">
      <p>Terse-style system prompt → ~65% fewer output tokens (up to 87%)</p>
    </div>
  </Card>

  <Card class="pt-4 border-t border-border gap-4 flex-wrap">
    <div>
      <p class="font-medium">Custom system prompt</p>
      <p class="text-sm text-text-muted">
        Appends your own instruction to every request
      </p>
    </div>
    <Toggle disabled />
  </Card>
</div>
</template>

<script setup>
// placeholder
</script>
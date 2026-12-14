<template>
  <div class="p-6 max-w-3xl mx-auto">
    <h2 class="text-2xl font-bold text-text-main mb-6">Token Saver</h2>
    <!-- ponytail: port dari 9router token-saver/page.js -->
    <p class="text-text-muted mb-4">
      Token compression sared — RTK, Headroom, Ponytail, PXPIPE, dan konfigurasi
      penyimpanan disetel secara manual. Semua aksi yang mengirim ke API
      dinon-aktifkan secara visual; handler lokal berupa no-op dengan ponytail.
    </p>
    <div class="space-y-6">
      <!-- RTK Compression Card -->
      <Card id="rtk">
        <div class="flex items-center justify-between mb-2">
          <h3 class="text-lg font-semibold flex items-center gap-2">
            <span class="material-symbols-outlined text-primary">bolt</span>
            RTK
          </h3>
          <Toggle
            ref="rtkToggle"
            disabled
            class="opacity-50"
          />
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

      <!-- Headroom Card -->
      <Card id="headroom">
        <div class="flex items-center justify-between mb-2">
          <h3 class="text-lg font-semibold flex items-center gap-2">
            <span class="material-symbols-outlined text-primary">headphones</span>
            Headroom
          </h3>
          <Toggle disabled class="opacity-50" />
        </div>
        <div class="px-2 pb-3 text-xs text-text-muted">
          <p>Compress prompts via /v1/compress before routing to the model</p>
        </div>
      </Card>

      <!-- Caveman Card -->
      <Card id="caveman">
        <div class="flex items-center justify-between mb-2">
          <h3 class="text-lg font-semibold flex items-center gap-2">
            <span class="material-symbols-outlined text-primary">sensitivity_high</span>
            Caveman
          </h3>
          <Toggle disabled class="opacity-50" />
        </div>
        <div class="px-2 pb-3 text-xs text-text-muted">
          <p>Terse-style system prompt → ~65% fewer output tokens (up to 87%)</p>
        </div>
      </Card>

      <!-- Ponytail Card -->
      <Card id="ponytail">
        <div class="flex items-center justify-between mb-2">
          <h3 class="text-lg font-semibold flex items-center gap-2">
            <span class="material-symbols-outlined text-primary">text_format</span>
            Ponytail
          </h3>
          <Toggle disabled class="opacity-50" />
        </div>
        <div class="px-2 pb-3 text-xs text-text-muted">
          <p>Bias the model toward minimal code: YAGNI, reuse stdlib, deletion over addition</p>
        </div>
      </Card>

      <!-- Custom Prompt Card -->
      <Card>
        <div class="flex items-center justify-between mb-2">
          <h3 class="text-lg font-semibold flex items-center gap-2">
            <span class="material-symbols-outlined text-primary">edit</span>
            Custom Prompt
          </h3>
          <Toggle disabled class="opacity-50" />
        </div>
        <div class="px-2 pb-3">
          <p class="text-sm text-text-muted">
            Appends your own instruction to every request
          </p>
          <textarea
            rows="2"
            class="w-full rounded border border-border bg-transparent p-2 text-xs"
            disabled
          />
          <p class="text-xs text-text-muted mt-1">Applied to every provider and model. Sent as-is to upstream.</p>
        </div>
      </Card>
    </div>
  </div>
</template>

<script setup>
// placeholder
</script>
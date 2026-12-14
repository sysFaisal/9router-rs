<script setup>
</script>

<template>
<div class="flex flex-col gap-6">
  <!-- ponytail: port dari 9router media-providers/combo/[id]/page.js -->
  <!-- Header -->
  <div class="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
    <div class="flex items-center gap-3 min-w-0">
      <a href="/dashboard/media-providers/web" class="text-text-muted hover:text-primary">
        <span class="material-symbols-outlined">arrow_back</span>
        Web Providers
      </a>
      <div class="size-10 rounded-lg bg-brand-500/10 flex items-center justify-center">
        <span class="material-symbols-outlined text-primary">layers</span>
      </div>
      <div class="min-w-0">
        <p class="text-xs text-text-muted">Web Fetch Combo</p>
        <code class="text-lg font-semibold font-mono">My Combo</code>
      </div>
    </div>
    <Button variant="outline" icon="delete" @click="noop">Delete</Button>
  </div>

  <!-- Settings Card -->
  <Card>
    <h2 class="text-lg font-semibold mb-3">Settings</h2>
    <div class="flex flex-col gap-4">
      <div>
        <Input label="Combo Name" value="My Combo" />
        <p class="text-[10px] text-text-muted mt-0.5">Only letters, numbers, -, _ and .</p>
      </div>
      <div class="flex items-center justify-between">
        <div>
          <p class="text-sm font-medium">Round Robin</p>
          <p class="text-xs text-text-muted">Rotate providers across requests instead of strict fallback order.</p>
        </div>
        <Toggle :checked="false" />
      </div>
    </div>
  </Card>

  <!-- Providers Card -->
  <Card>
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
      <div>
        <h2 class="text-lg font-semibold">Providers</h2>
        <p class="text-xs text-text-muted">Tried in order (top-down) or rotated when round-robin is on.</p>
      </div>
      <Button size="sm" icon="add">Add Provider</Button>
    </div>
    <div v-if="providers.length === 0" class="text-center py-6 border border-dashed border-border rounded-xl text-text-muted text-sm">
      No providers yet.
    </div>
    <div v-else class="flex flex-col gap-2">
      <div v-for="(entry, idx) in providers" :key="`${entry}-${idx}`" class="flex items-center gap-3 p-2 rounded-lg bg-black/[0.02] dark:bg-white/[0.02]">
        <span class="text-xs text-text-muted w-5 text-center">{{ idx + 1 }}</span>
        <span>
          <span class="text-xs text-text-muted w-5 text-center">1</span>
        </span>
        <img
          :src="`/providers/${entry.providerId}.png`"
          :alt="entry.providerName || 'Provider'"
          :class="`object-contain rounded shrink-0`"
          :size="24"
          fallbackText="entry.providerName?.slice(0, 2).toUpperCase()"
          fallbackColor="entry.providerColor"
        />
        <div class="min-w-0 flex-1">
          <div class="text-sm font-medium truncate">{{ entry.providerName || entry.providerId }}</div>
          <code v-if="entry.model" class="text-[10px] text-text-muted font-mono truncate block">{{ entry.model }}</code>
        </div>
        <div class="flex items-center gap-0.5">
          <button @click="handleMove(idx, -1)" :disabled="idx === 0" class="p-1 rounded" title="Move up">
            <span class="material-symbols-outlined text-[16px]">arrow_upward</span>
          </button>
          <button @click="handleMove(idx, 1)" :disabled="idx < providers.length - 1" class="p-1 rounded" title="Move down">
            <span class="material-symbols-outlined text-[16px]">arrow_downward</span>
          </button>
          <button @click="handleRemoveProvider(idx)" class="p-1 rounded text-text-muted hover:text-red-500 hover:bg-red-500/10" title="Remove">
            <span class="material-symbols-outlined text-[16px]">close</span>
          </button>
        </div>
      </div>
    </div>
  </Card>

  <!-- Test Example Card -->
  <Card>
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
      <h2 class="text-lg font-semibold">Test Example</h2>
      <Button size="sm" icon="play_arrow" @click="handleTest" :disabled="testing || providers.length === 0">
        {{ testing ? "Running..." : "Run" }}
      </Button>
    </div>
    <pre class="text-xs font-mono bg-black/[0.03] dark:bg-white/[0.03] p-3 rounded-lg overflow-x-auto whitespace-pre-wrap break-all">
      curl -X POST http://localhost:20128/v1/web/fetch \
        -H "Content-Type: application/json" \
        -H "Authorization: Bearer YOUR_KEY" \
        -d '{"model": "My Combo", "url": "https://example.com", "format": "markdown"}'
    </pre>
    <p v-if="testError" class="mt-3 text-xs text-red-500 break-words">Failed to test: network error</p>
    <div v-if="testResult" class="mt-3 flex flex-col gap-3">
      <span v-if="testResult.latencyMs != null" class="text-[11px] text-text-muted">⚡ {{ testResult.latencyMs }}ms</span>
      <div v-if="testResult.imageUrl" class="mt-2 flex items-center gap-1 text-xs text-text-muted hover:text-primary transition-colors">
        <span class="material-symbols-outlined text-[14px]">download</span>
        Download
      </div>
      <img :src="testResult.imageUrl" alt="Generated" class="max-w-full rounded-lg border border-border" loading="lazy" decoding="async" />
      <div v-if="testResult.audioUrl" class="mt-2">
        <a :href="testResult.audioUrl" download="speech.mp3" class="inline-flex items-center gap-1 text-xs text-text-muted hover:text-primary transition-colors">
          <span class="material-symbols-outlined text-[14px]">download</span>
          Download
        </a>
        <audio controls :src="testResult.audioUrl" class="w-full" />
      </div>
      <pre v-if="testResult.json" class="text-xs font-mono bg-black/[0.03] dark:bg-white/[0.03] p-3 rounded-lg overflow-auto max-h-[300px] whitespace-pre-wrap break-all">
        {{ testResult.json }}
      </pre>
    </div>
  </Card>

  <!-- Usage Logs Card -->
  <Card>
    <h2 class="text-lg font-semibold mb-3">Usage Logs</h2>
    <p class="text-xs text-text-muted italic">No usage yet.</p>
  </Card>

  <!-- Model Picker - static display only -->
  <div v-if="false">
    <ModelSelectModal
      :isOpen="false"
      @close="onClose"
      @select="onSelect"
      @deselect="onDeselect"
      title="Add Web Fetch Model"
      kindFilter="webFetch"
      :addedModelValues="[]"
      :modelAliases="modelAliases"
      :closeOnSelect="false"
    />
  </div>
</div>
</template>

<script setup>
const noop = () => {}
</script>
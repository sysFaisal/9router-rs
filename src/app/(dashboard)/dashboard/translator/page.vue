<template>
<div class="p-8 space-y-3">
  <div class="flex items-center justify-between mb-2">
    <div>
      <h1 class="text-2xl font-bold text-text-main">Translator Debug</h1>
      <p class="text-sm text-text-muted mt-1">Replay request flow</p>
    </div>
  </div>

  <div class="flex items-center gap-2 flex-wrap justify-end">
    <span class="text-xs text-text-muted/70 font-sans text-[10px]">src:</span>
    <span class="material-symbols-outlined text-text-muted text-[14px]">arrow_forward</span>
    <span class="text-xs text-text-muted/70 font-sans text-[10px]">dst:</span>
    <span class="material-symbols-outlined text-text-muted text-[14px]">arrow_forward</span>
    <span class="text-xs text-text-muted/70 font-sans text-[10px]">provider:</span>
    <span class="text-xs text-text-muted/70 font-sans text-[10px]">model:</span>
  </div>

  <Card>
    <div class="p-4 space-y-3">
      <div class="flex items-center justify-between">
        <button type="button" aria-expanded="false" class="flex items-center gap-2 flex-1 text-left">
          <span class="material-symbols-outlined text-[20px] text-text-muted">expand_more</span>
          <span class="text-xs font-mono text-text-muted w-4">1</span>
          <h3 class="text-sm font-semibold text-text-main">Client Request</h3>
          <span class="text-xs text-mono">(1_req_client.json)</span>
        </button>
        <button size="sm" variant="ghost" icon="folder_open" />
        <button size="sm" variant="outline" icon="data_object">Format</button>
        <button size="sm" variant="outline" icon="content_copy">Copy</button>
        <button size="sm" icon="arrow_forward">→ OpenAI</button>
      </div>
      <!-- Editor removed - static display only -->
      <div class="flex gap-2 flex-wrap">
        <Button size="sm" variant="outline" icon="folder_open">Load</Button>
        <Button size="sm" variant="outline" icon="data_object">Format</Button>
        <Button size="sm" variant="outline" icon="content_copy">Copy</Button>
        <Button size="sm" icon="arrow_forward">→ OpenAI</Button>
      </div>
    </div>
  </Card>
</div>
</template>
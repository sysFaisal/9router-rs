<template>
<div>
  <!-- ponytail: port dari 9router console-log/page.js -->
  <Card>
    <div class="flex items-center justify-end px-4 pt-3 pb-2">
      <span class="text-xs text-text-muted">Clear</span>
    </div>
    <div
      role="log"
      aria-live="polite"
      class="bg-surface-2 rounded-[14px] p-4 text-xs font-mono h-[28vh] min-h-[280px] max-h-[400px] overflow-y-auto"
    >
      <span class="text-text-muted">No console logs yet.</span>
    </div>
  </Card>
</div>
</template>
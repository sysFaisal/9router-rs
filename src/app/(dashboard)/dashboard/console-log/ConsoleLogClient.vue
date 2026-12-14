<template>
<div>
  <!-- ponytail: port dari 9router console-log/ConsoleLogClient.js -->
  <Card>
    <div class="flex items-center justify-end px-4 pt-3 pb-2">
      <Button
        size="sm"
        variant="outline"
        icon="delete"
        title="Clear"
      >
        Clear
      </Button>
    </div>
    <div class="bg-surface-2 rounded-b-[14px] p-4 text-xs font-mono h-[calc(100dvh-14rem)] min-h-[280px] overflow-y-auto">
      <span class="text-text-muted">No console logs yet.</span>
    </div>
  </Card>
</div>
</template>

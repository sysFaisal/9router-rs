<template>
<div class="space-y-6 p-6">
  <!-- ponytail: port dari 9router pxpipe/PxpipeClient.js -->
  <div class="flex items-center justify-between flex-wrap gap-3">
    <h2 class="text-lg font-semibold flex items-center gap-2">
      <span class="material-symbols-outlined text-primary">image</span>
      PXPIPE Dashboard
    </h2>
    <div class="flex items-center gap-2">
      <a
        href="/dashboard/token-saver"
        class="text-xs text-primary underline hover:opacity-80"
      >
        Token Saver settings
      </a>
      <Button
        size="sm"
        variant="ghost"
        disabled
        class=""
      >
        Refreshing…
      </Button>
    </div>
  </div>

  <!-- Status Summary -->
  <Card class="p-4">
    <div class="flex items-center justify-between flex-wrap gap-3 mb-4">
      <div>
        <p class="font-medium">Status</p>
        <span
          class="text-xs px-2 py-0.5 rounded bg-warning/15 text-warning"
        >
          Not installed
        </span>
      </div>
      <p>Enabled in pipeline: false</p>
    </div>
  </Card>

  <!-- Token Savings Card -->
  <Card class="p-4">
    <div class="flex items-center justify-between flex-wrap gap-3 mb-4">
      <h3 class="font-medium">Token savings (estimated)</h3>
      <div class="flex items-center gap-1 rounded-full lg-inset p-1">
        <button
          key="today"
          type="button"
          aria-pressed="false"
          class="px-3 py-1 rounded-full text-xs font-medium transition-colors text-text-muted hover:text-text-main hover:bg-surface-2"
        >
          Today
        </button>
        <button
          key="yesterday"
          type="button"
          aria-pressed="false"
          class="px-3 py-1 rounded-full text-xs font-medium transition-colors text-text-muted hover:text-text-main hover:bg-surface-2"
        >
          Yesterday
        </button>
        <button
          key="last7d"
          type="button"
          aria-pressed="false"
          class="px-3 py-1 rounded-full text-xs font-medium transition-colors text-text-muted hover:text-text-main hover:bg-surface-2"
        >
          7 days
        </button>
        <button
          key="all"
          type="button"
          aria-pressed="false"
          class="px-3 py-1 rounded-full text-xs font-medium transition-colors text-text-muted hover:text-text-main hover:bg-surface-2"
        >
          All time
        </button>
      </div>
    </div>
    <div class="grid grid-cols-2 md:grid-cols-4 gap-4 text-center">
      <div>
        <p class="text-xs text-text-muted">Original tokens</p>
        <p class="text-lg font-semibold">—</p>
      </div>
      <div>
        <p class="text-xs text-text-muted">After PXPIPE</p>
        <p class="text-lg font-semibold">—</p>
      </div>
      <div>
        <p class="text-xs text-text-muted">Saved</p>
        <p class="text-lg font-semibold text-success">—</p>
      </div>
      <div>
        <p class="text-xs text-text-muted">Reduction</p>
        <p class="text-lg font-semibold text-success">—</p>
      </div>
    </div>
    <p class="text-xs text-text-muted mt-3">
      Estimates from body size before/after imaging; billed usage per request
      (recorded on the Usage page) remains the ground truth. Images generated:
      — · avg compression time: — · errors: —
    </p>
  </Card>

  <!-- Recent History Card -->
  <Card class="p-4">
    <h3 class="font-medium mb-3">Tokens saved — last 30 days</h3>
    <div class="h-32 flex items-center justify-center text-text-muted text-sm">
      No savings recorded yet — enable PXPIPE in the Token Saver and route a large Claude-format request.
    </div>
  </Card>

  <!-- History Table Card -->
  <Card class="p-4">
    <h3 class="font-medium mb-3">History</h3>
    <div class="overflow-x-auto">
      <table class="w-full text-sm">
        <thead>
          <tr class="text-left text-xs text-text-muted border-b border-border">
            <th class="py-2 pr-3">Time</th>
            <th class="py-2 pr-3">Model</th>
            <th class="py-2 pr-3 text-right">Original</th>
            <th class="py-2 pr-3 text-right">Compressed</th>
            <th class="py-2 pr-3 text-right">Saved</th>
            <th class="py-2 pr-3 text-right">%</th>
            <th class="py-2 pr-3 text-right">Duration</th>
            <!-- Status -->
            <th class="py-2">Status</th>
          </tr>
          </thead>
          <tbody>
            <tr>
              <td colspan="8" class="py-6 text-center text-text-muted text-sm">
                No PXPIPE activity yet
              </td>
            </tr>
          </tbody>
        </table>
      </div>
  </Card>

  <!-- Logs Card -->
  <Card id="logs" class="p-4">
    <h3 class="font-medium mb-3">PXPIPE Logs</h3>
    <p class="text-sm text-text-muted">No install log yet.</p>
  </Card>
</div>
</template>

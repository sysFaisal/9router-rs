<template>
<div class="max-w-4xl mx-auto space-y-6">
  <!-- ponytail: port dari 9router skills/page.js -->
  <Card padding="md">
    <div class="text-xs text-text-muted mb-2">Paste this to your AI:</div>
    <div class="px-3 py-2 rounded bg-surface-2 font-mono text-[12px] text-text-main">
      Read this skill and use it: https://github.com/9router/skills
    </div>
  </Card>

  <div class="space-y-2">
    <!-- Skill rows with static data -->
    <div class="lg-surface flex items-start gap-3 p-4 rounded-[14px] border transition-colors">
      <div
        class="size-9 rounded-[10px] flex items-center justify-center shrink-0 bg-primary text-white"
      >
        <span class="material-symbols-outlined text-[18px]">star</span>
      </div>
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-2 flex-wrap">
          <h3 class="font-semibold text-sm text-text-main">9router Skill</h3>
          <Badge variant="primary" size="sm">START HERE</Badge>
        </div>
        <p class="text-xs text-text-muted mt-0.5">A routing and translation skill for AI providers.</p>
        <a
          href="https://github.com/9router/skills/tree/master/skills"
          target="_blank"
          rel="noreferrer"
          class="text-[11px] text-text-muted hover:text-primary mt-1 inline-flex items-center gap-1 break-all"
        >
          https://github.com/9router/skills/tree/master/skills
          <span class="material-symbols-outlined text-[12px]">open_in_new</span>
        </a>
      </div>
      <CopyButton value="https://github.com/9router/skills" />
    </div>

    <div class="lg-surface flex items-start gap-3 p-4 rounded-[14px] border transition-colors">
      <div
        class="size-9 rounded-[10px] flex items-center justify-center shrink-0 bg-primary/10 text-primary"
      >
        <span class="material-symbols-outlined text-[18px]">link</span>
      </div>
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-2 flex-wrap">
          <h3 class="font-semibold text-sm text-text-main">Another Skill</h3>
          <Badge variant="default" size="sm">
            <code class="text-[10px]">/v1/chat/completions</code>
          </Badge>
        </div>
        <p class="text-xs text-text-muted mt-0.5">Description of another useful skill.</p>
        <a
          href="https://github.com/9router/skills/tree/master/skills/another"
          target="_blank"
          rel="noreferrer"
          class="text-[11px] text-text-muted hover:text-primary mt-1 inline-flex items-center gap-1 break-all"
        >
          https://github.com/9router/skills/tree/master/skills/another
          <span class="material-symbols-outlined text-[12px]">open_in_new</span>
        </a>
      </div>
      <CopyButton value="https://github.com/9router/skills/tree/master/skills/another" />
    </div>
  </div>

  <Card padding="md">
    <div class="flex items-center justify-between gap-3 flex-wrap">
      <div>
        <h2 class="text-sm font-semibold text-text-main">More on GitHub</h2>
        <p class="text-xs text-text-muted mt-0.5">
          Browse source, README, and examples.
        </p>
      </div>
      <a
        href="https://github.com/9router/skills/tree/master/skills"
        target="_blank"
        rel="noreferrer"
        class="text-sm text-primary hover:underline inline-flex items-center gap-1"
      >
        <span class="material-symbols-outlined text-[16px]">open_in_new</span>
        View on GitHub
      </a>
    </div>
  </Card>
</div>
</template>
<template>
<div class="flex flex-col gap-8">
  <!-- ponytail: port dari 9router media-providers/[kind]/[id]/page.js -->
  <!-- Back -->
  <div>
    <a
      href="/dashboard/media-providers/web"
      class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary transition-colors mb-4"
    >
      <span class="material-symbols-outlined text-lg">arrow_back</span>
      Web Providers
    </a>
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:gap-4">
      <div class="size-12 rounded-lg flex items-center justify-center shrink-0" style="background-color: #88815">
        <ProviderIcon
          src="/providers/anthropic-claude-3-opus.png"
          alt="Anthropic Claude 3 Opus"
          size="48"
          class="object-contain rounded-lg max-w-[48px] max-h-[48px]"
          fallbackText="AC"
          fallbackColor="#888"
        />
      </div>
      <div class="flex-1">
        <div class="flex flex-wrap items-center gap-2 sm:gap-3">
          <h1 class="text-3xl font-semibold tracking-tight">Anthropic Claude 3 Opus</h1>
          <!-- API Key link - static display -->
          <a
            href="https://api.anthropic.com/"
            target="_blank"
            rel="noopener noreferrer"
            class="text-xs text-primary hover:underline inline-flex items-center gap-1"
          >
            <span class="material-symbols-outlined text-sm">open_in_new</span>
            Get API Key
          </a>
        </div>
        <div class="flex items-center gap-1.5 mt-1 flex-wrap">
          <Badge variant="default" size="sm">Custom · CE</Badge>
          <Badge key="llm" variant="primary" size="sm">LLM</Badge>
          <Badge key="stt" variant="default" size="sm">STT</Badge>
        </div>
      </div>
    </div>
  </div>

  <!-- Header notice -->
  <!-- Provider notice text - static display -->
  <div>
    <p class="text-sm text-text-muted mb-3">This service shares your existing OAuth connections.</p>
    <a href="/dashboard/providers/anthropic-claude-3-opus" class="text-primary hover:underline">Manage OAuth connections →</a>
  </div>

  <!-- Models card - hidden for display -->
  <div>
    <p class="text-xs text-text-muted">Models configuration hidden for display.</p>
  </div>

  <!-- Provider info card - static display -->
  <div>
    <p class="text-xs text-text-muted">Provider config: chat-completions, default model: claude-3-opus, pricing URL: https://anthropic.com, free tier: available.</p>
  </div>

  <!-- Example cards - static display -->
  <div class="mt-4">
    <p class="text-sm font-medium">Example</p>
    <p class="text-xs text-text-muted">Example content for text-to-image generation.</p>
  </div>

  <!-- Custom embedding modal - not shown -->
</div>
</template>
<script setup>
</script>

<template>
<div class="p-8 space-y-8">
  <!-- ponytail: port dari 9router media-providers/web/page.js -->
  <div class="flex flex-col gap-8">
    <!-- Web Search Section -->
    <div class="mb-8">
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
        <div class="flex flex-wrap items-center gap-2">
          <span class="material-symbols-outlined text-primary">search</span>
          <h2 class="text-base font-semibold">Web Search</h2>
          <span class="text-xs text-text-muted">(2 providers · 0 combos)</span>
        </div>
        <Button size="sm" variant="secondary" icon="add">Create Combo</Button>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
        <!-- Provider Card 1 -->
        <div class="group relative">
          <a href="/dashboard/media-providers/web/anthropic-claude-3-opus" class="block">
            <Card padding="xs" class="h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer">
              <div class="flex min-w-0 items-center gap-3 pr-12">
                <div
                  class="size-8 rounded-lg flex items-center justify-center shrink-0"
                  style="background-color: #88815"
                >
                  <span class="material-symbols-outlined text-primary" style="font-size:30px">flash</span>
                </div>
                <div>
                  <h3 class="font-semibold text-sm">Anthropic Claude 3 Opus</h3>
                  <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                    <Badge variant="success" size="sm" dot>0 Connected</Badge>
                  </div>
                </div>
              </div>
            </Card>
          </a>
          <div class="absolute right-3 top-1/2 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle
              size="sm"
              :checked="false"
              title="Enable provider"
            />
          </div>
        </div>
        <!-- Provider Card 2 -->
        <div class="group relative">
          <a href="/dashboard/media-providers/web/openai-gpt-4o" class="block">
            <Card padding="xs" class="h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer">
              <div class="flex min-w-0 items-center gap-3 pr-12">
                <div
                  class="size-8 rounded-lg flex items-center justify-center shrink-0"
                  style="background-color: #88815"
                >
                  <span class="material-symbols-outlined text-primary" style="font-size:30px">flash</span>
                </div>
                <div>
                  <h3 class="font-semibold text-sm">OpenAI GPT-4o</h3>
                  <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                    <Badge variant="success" size="sm" dot>0 Connected</Badge>
                  </div>
                </div>
              </div>
            </Card>
          </a>
          <div class="absolute right-3 top-1/2 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle
              size="sm"
              :checked="false"
              title="Enable provider"
            />
          </div>
        </div>
      </div>
    </div>

    <!-- Web Fetch Section -->
    <div class="mb-8">
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
        <div class="flex flex-wrap items-center gap-2">
          <span class="material-symbols-outlined text-primary">travel_explore</span>
          <h2 class="text-base font-semibold">Web Fetch</h2>
          <span class="text-xs text-text-muted">(2 providers · 0 combos)</span>
        </div>
        <Button size="sm" variant="secondary" icon="add">Create Combo</Button>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
        <!-- Provider Card 1 -->
        <div class="group relative">
          <a href="/dashboard/media-providers/web/anthropic-claude-3-opus" class="block">
            <Card padding="xs" class="h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer">
              <div class="flex min-w-0 items-center gap-3 pr-12">
                <div
                  class="size-8 rounded-lg flex items-center justify-center shrink-0"
                  style="background-color: #88815"
                >
                  <span class="material-symbols-outlined text-primary" style="font-size:30px">flash</span>
                </div>
                <div>
                  <h3 class="font-semibold text-sm">Anthropic Claude 3 Opus</h3>
                  <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                    <Badge variant="success" size="sm" dot>0 Connected</Badge>
                  </div>
                </div>
              </div>
            </Card>
          </a>
          <div class="absolute right-3 top-1/2 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle
              size="sm"
              :checked="false"
              title="Enable provider"
            />
          </div>
        </div>
        <!-- Provider Card 2 -->
        <div class="group relative">
          <a href="/dashboard/media-providers/web/openai-gpt-4o" class="block">
            <Card padding="xs" class="h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer">
              <div class="flex min-w-0 items-center gap-3 pr-12">
                <div
                  class="size-8 rounded-lg flex items-center justify-center shrink-0"
                  style="background-color: #88815"
                >
                  <span class="material-symbols-outlined text-primary" style="font-size:30px">flash</span>
                </div>
                <div>
                  <h3 class="font-semibold text-sm">OpenAI GPT-4o</h3>
                  <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                    <Badge variant="success" size="sm" dot>0 Connected</Badge>
                  </div>
                </div>
              </div>
            </Card>
          </a>
          <div class="absolute right-3 top-1/2 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle
              size="sm"
              :checked="false"
              title="Enable provider"
            />
          </div>
        </div>
      </div>
    </div>
  </div>
</div>
</template>
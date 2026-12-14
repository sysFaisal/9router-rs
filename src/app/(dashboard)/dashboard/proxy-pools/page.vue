<script setup>
</script>

<template>
<div class="mx-auto flex w-full max-w-5xl flex-col gap-4 px-1 sm:gap-6 sm:px-0">
  <!-- ponytail: port dari 9router proxy-pools/page.js -->
  <div class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
    <div>
      <h1 class="text-xl font-semibold sm:text-2xl">Proxy Pools</h1>
    </div>
    <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
      <div class="relative">
        <Button size="sm" variant="secondary" icon="rocket_launch" aria-expanded="false" aria-haspopup="menu" aria-controls="relay-menu">
          Deploy Relay
        </Button>
        <Button size="sm" variant="secondary" icon="upload">Batch Import</Button>
        <Button size="sm" icon="add">Add Proxy Pool</Button>
      </div>

      <!-- Relay Menu -->
      <div id="relay-menu" role="menu" aria-label="Deploy relay" class="absolute left-0 top-full z-50 mt-1 w-48 rounded-[16px] lg-menu p-1.5 sm:left-auto sm:right-0">
        <button type="button" role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5">
          <span class="material-symbols-outlined text-[20px] text-orange-500">cloud</span>
          Cloudflare Relay
        </button>
        <button type="button" role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5">
          <span class="material-symbols-outlined text-[20px] text-blue-500">cloud_upload</span>
          Vercel Relay
        </button>
        <button type="button" role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5">
          <span class="material-symbols-outlined text-[20px] text-green-500">terminal</span>
          Deno Relay
        </button>
        <button type="button" role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5">
          <span class="material-symbols-outlined text-[20px] text-teal-500">deployed_code</span>
          Netlify Relay
        </button>
      </div>

      <Button size="sm" variant="secondary" icon="rocket_launch" aria-expanded="false" aria-haspopup="menu" aria-controls="relay-menu">
        Deploy Relay
      </Button>
    </div>
  </div>

  <Card>
    <div class="mb-4 flex flex-wrap items-center gap-2">
      <span class="flex items-center gap-2 text-xs text-text-muted">
        Status
        <select id="proxy-pool-status-filter" class="rounded-lg border border-border bg-background px-2 py-1.5 text-sm text-text-main">
          <option value="all">All</option>
          <option value="enabled">Enabled</option>
          <option value="disabled">Disabled</option>
        </select>
      </span>
      <span class="flex items-center gap-1.5 text-xs text-text-muted cursor-pointer">
        <input type="checkbox" checked class="size-4 rounded border-black/20 dark:border-white/20" />
        Select all visible
      </span>
      <Badge variant="default">Total: 0</Badge>
      <Badge variant="success">Active: 0</Badge>
      <span class="text-xs text-text-muted">Showing 0 · Shift+click to select a range</span>
    </div>
  </Card>

  <!-- Modals (all no-op) -->
  <Modal :is-open="false" title="Batch Import Proxies">
    <div class="flex flex-col gap-4">
      <div>
        <label for="batch-proxy-text" class="text-sm font-medium text-text-main mb-1 block">
          Paste Proxy List (One per line)
        </label>
        <textarea id="batch-proxy-text" value="" class="w-full min-h-[180px] py-2.5 px-3.5 text-sm text-text-main lg-inset rounded-[14px] focus:outline-none focus:ring-2 focus:ring-primary/25 focus:border-primary/50 transition-all" />
        <p class="text-xs text-text-muted mt-1">
          Supported formats: protocol://user:pass@host:port, host:port:user:pass
        </p>
      </div>
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <Button fullWidth disabled>Importing...</Button>
        <Button fullWidth variant="ghost" disabled>Cancel</Button>
      </div>
    </div>
  </Modal>

  <Modal :is-open="false" title="Deploy Vercel Relay">
    <div class="flex flex-col gap-4">
      <div class="rounded-lg bg-blue-500/5 border border-blue-500/10 p-3 flex flex-col gap-1.5">
        <p class="text-sm text-text-main font-medium">What is Vercel Relay?</p>
        <p class="text-xs text-text-muted">
          Deploys an edge relay function to Vercel. All AI provider requests will be forwarded through Vercel's edge network, masking your real IP from providers.
        </p>
        <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
          <li>Your IP is replaced by Vercel's dynamic edge IPs (hundreds of IPs across 20+ global regions)</li>
          <li>Vercel serves millions of apps — providers can't block Vercel IPs without affecting legitimate traffic</li>
          <li>Free tier: 100GB bandwidth/month, 500K edge invocations</li>
          <li>Deploy multiple relays on different accounts for more IP diversity</li>
        </ul>
      </div>
      <Input label="Vercel API Token" value="" placeholder="your-vercel-api-token" type="password" />
      <Input label="Project Name" value="" placeholder="my-relay" hint="Unique name for your Vercel project. Leave empty for auto-generated name." />
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <Button fullWidth>Deploying... (may take ~1 min)</Button>
        <Button fullWidth variant="ghost" disabled>Cancel</Button>
      </div>
    </div>
  </Modal>

  <Modal :is-open="false" title="Deploy Cloudflare Relay">
    <div class="flex flex-col gap-4">
      <div class="rounded-lg bg-orange-500/5 border border-orange-500/10 p-3 flex flex-col gap-1.5">
        <p class="text-sm text-text-main font-medium">What is Cloudflare Relay?</p>
        <p class="text-xs text-text-muted">
          Deploys a Cloudflare Worker as a proxy relay. All AI provider requests will be forwarded through Cloudflare's global edge network.
        </p>
        <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
          <li>High performance global routing and IP masking via Cloudflare Workers</li>
          <li>Free tier: 100,000 requests per day</li>
          <li>Requires Cloudflare Account ID and a Workers API Token (Edit Workers permission)</li>
        </ul>
      </div>
      <Input label="Account ID" value="" placeholder="your-cloudflare-account-id" />
      <Input label="API Token" value="" placeholder="your-cloudflare-api-token" type="password" />
      <Input label="Worker Name" value="" placeholder="my-relay" hint="Unique name for your Cloudflare Worker. Leave empty for auto-generated name." />
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <Button fullWidth>Deploying...</Button>
        <Button fullWidth variant="ghost" disabled>Cancel</Button>
      </div>
    </div>
  </Modal>

  <Modal :is-open="false" title="Deploy Deno Relay">
    <div class="flex flex-col gap-4">
      <div class="rounded-lg bg-black/5 dark:bg-white/5 border border-black/10 dark:border-white/10 p-3 flex flex-col gap-1.5">
        <p class="text-sm text-text-main font-medium">What is Deno Relay?</p>
        <p class="text-xs text-text-muted">
          Deploys a relay worker to Deno Deploy's global edge network. All AI provider requests are forwarded through Deno's edge, masking your real IP.
        </p>
        <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
          <li>Deno Deploy v2 runs on a high-performance global edge network</li>
          <li>Free tier: 1M requests & 100GiB outbound traffic per month</li>
          <li>No per-request CPU time limits (unlike Vercel/Cloudflare)</li>
          <li>Support up to 20 active apps & 50 custom domains</li>
          <li>Deploy multiple relays for maximum IP diversity</li>
        </ul>
      </div>
      <Input label="Deno Deploy API Token" value="" placeholder="ddo_xxxxxxxxxxxxxxxx" type="password" />
      <Input label="Organization Domain" value="" placeholder="your-org.deno.net" hint="Organization's default domain. Your relay URL will be in the format: https://my-relay.your-org.deno.net" />
      <Input label="App Name" value="" placeholder="deno-relay" hint="Unique app name. Leave empty for auto-generated name." />
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <Button fullWidth>Deploying...</Button>
        <Button fullWidth variant="ghost" disabled>Cancel</Button>
      </div>
    </div>
  </Modal>

  <Modal :is-open="false" title="Deploy Netlify Relay">
    <div class="flex flex-col gap-4">
      <div class="rounded-lg bg-teal-500/5 border border-teal-500/10 p-3 flex flex-col gap-1.5">
        <p class="text-sm text-text-main font-medium">What is Netlify Relay?</p>
        <p class="text-xs text-text-muted">
          Deploys a serverless relay function to Netlify's global edge network. All AI provider requests are forwarded through Netlify's edge, masking your real IP.
        </p>
        <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
          <li>Runs on Netlify Functions with a 60-second execution limit and streaming support</li>
          <li>Free tier: 125,000 function invocations and 100GB bandwidth per month</li>
          <li>Relay URL format: https://your-site.netlify.app/.netlify/functions/relay</li>
          <li>Deploy multiple relays on different accounts for more IP diversity</li>
        </ul>
      </div>
      <Input label="Netlify API Token" value="" placeholder="nfp_xxxxxxxxxxxxxxxx" type="password" />
      <Input label="Site Name" value="" placeholder="netlify-relay" hint="Unique site name (lowercase letters, numbers, hyphens). Your relay URL will be https://site-name.netlify.app/.netlify/functions/relay" />
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <Button fullWidth>Deploying... (may take ~1 min)</Button>
        <Button fullWidth variant="ghost" disabled>Cancel</Button>
      </div>
    </div>
  </Modal>

  <!-- Form Modal -->
  <Modal :is-open="false" title="Add Proxy Pool">
    <div class="flex flex-col gap-4">
      <Input label="Name" value="" placeholder="Office Proxy" />
      <Input label="Proxy URL" value="" placeholder="http://127.0.0.1:7897" />
      <Input label="No Proxy" value="" placeholder="localhost,127.0.0.1,.internal" hint="Comma-separated hosts/domains to bypass proxy" />

      <div class="flex flex-col gap-3 rounded-lg border border-border/50 p-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <p class="font-medium text-sm">Active</p>
          <p class="text-xs text-text-muted">Inactive pools are ignored by runtime resolution.</p>
        </div>
        <Toggle :checked="false" />
      </div>

      <div class="flex flex-col gap-3 rounded-lg border border-border/50 p-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <p class="font-medium text-sm">Strict Proxy</p>
          <p class="text-xs text-text-muted">Fail request if proxy is unreachable instead of falling back to direct.</p>
        </div>
        <Toggle :checked="false" />
      </div>

      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <Button fullWidth>Saving...</Button>
        <Button fullWidth variant="ghost" disabled>Cancel</Button>
      </div>
    </div>
  </Modal>

  <!-- Confirm Modal -->
  <ConfirmModal :is-open="false" @close="noop" />
</div>
</template>
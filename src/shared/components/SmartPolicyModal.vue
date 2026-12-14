<!-- ponytail: port 1:1 dari 9router src/shared/components/SmartPolicyModal.js. Save Policy asal hanya meneruskan pilihan ke callback pemakai (tanpa jaringan langsung) — dipertahankan sebagai emit `save` lokal; pemakai slice statis yang menanganinya tidak menyimpan apa pun. -->
<script setup>
import { computed, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Badge from "@/shared/components/Badge.vue";
import { translate } from "@/i18n/runtime.js";

const QUICK_THRESHOLDS = [60, 70, 75, 80, 85, 90];

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  comboName: { type: String, default: undefined },
  currentPolicy: { type: String, default: "smart" },
  currentThreshold: { type: Number, default: 80 },
});

const emit = defineEmits(["close", "save", "update:isOpen"]);

const selectedPolicy = ref("smart");
const threshold = ref(80);

watch(
  () => [props.isOpen, props.currentPolicy, props.currentThreshold],
  () => {
    if (!props.isOpen) return;
    let initialPolicy = props.currentPolicy || "smart";
    if (initialPolicy.startsWith("smart-switch")) {
      initialPolicy = "smart";
    }
    selectedPolicy.value = initialPolicy;
    const base = props.currentThreshold || 0.8;
    const parsedThresh = Math.round(base * (base <= 1 ? 100 : 1));
    threshold.value = parsedThresh || 80;
  },
  { immediate: true },
);

const policies = computed(() => [
  {
    id: "smart",
    title: "Smart Switch",
    badge: "Adaptive ≥80%",
    badgeVariant: "success",
    icon: "auto_mode",
    recommended: true,
    desc: "Preserves warm prompt cache across turns. Seamlessly switches models if the conversation topic shifts with high confidence (≥80%).",
  },
  {
    id: "strict",
    title: "Strict Lock",
    badge: "1 Task = 1 Session",
    badgeVariant: "default",
    icon: "lock",
    desc: "Evaluates System One on turn 1, then locks that model for the entire session. Adds +0ms latency and zero extra router calls (100% prompt cache reuse).",
  },
  {
    id: "per-turn",
    title: "Per-Turn",
    badge: "Dynamic",
    badgeVariant: "default",
    icon: "refresh",
    desc: "Evaluates System One independently on every prompt without session stickiness.",
  },
  {
    id: "custom",
    title: "Custom Threshold",
    badge: `${translate("Adaptive")} ≥${threshold.value}%`,
    badgeVariant: "default",
    icon: "tune",
    desc: "Configure your own confidence threshold required to trigger a model switch.",
  },
]);

const modalTitle = computed(() => `${translate("Router Policy")} — ${props.comboName || translate("Combo")}`);

function onClose() {
  emit("update:isOpen", false);
  emit("close");
}

// ponytail: Save asal hanya callback lokal (tanpa jaringan langsung di file ini) — dipertahankan sebagai emit `save`; pemakai slice statis tidak menyimpan apa pun.
function handleSave() {
  const finalThreshold =
    selectedPolicy.value === "custom"
      ? threshold.value / 100
      : selectedPolicy.value === "smart"
        ? 0.8
        : 0;

  emit("save", {
    smartPolicy: selectedPolicy.value,
    sessionSticky: selectedPolicy.value !== "per-turn",
    confidenceThreshold: finalThreshold,
  });
  onClose();
}

function handlePolicyKeydown(event, id) {
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    selectedPolicy.value = id;
  }
}
</script>

<template>
  <Modal :is-open="isOpen" :title="modalTitle" size="lg" @close="onClose">
    <div class="flex flex-col gap-4">
      <p class="text-xs text-text-muted">
        Choose how the System One router manages model selection across conversation turns:
      </p>

      <div class="flex flex-col gap-2.5">
        <div
          v-for="policy in policies"
          :key="policy.id"
          role="radio"
          :aria-checked="selectedPolicy === policy.id"
          tabindex="0"
          class="relative flex flex-col rounded-[14px] border p-3 cursor-pointer transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40"
          :class="
            selectedPolicy === policy.id
              ? 'border-brand-500 bg-brand-500/5'
              : 'border-border/60 hover:border-border hover:bg-black/[0.01] dark:hover:bg-white/[0.01]'
          "
          @click="selectedPolicy = policy.id"
          @keydown="handlePolicyKeydown($event, policy.id)"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <span
                class="size-4 rounded-full border flex items-center justify-center shrink-0 transition-all"
                :class="
                  selectedPolicy === policy.id
                    ? 'border-brand-500 bg-brand-500/10 text-primary'
                    : 'border-border-subtle bg-surface'
                "
              >
                <span v-if="selectedPolicy === policy.id" class="size-1.5 rounded-full bg-brand-500" />
              </span>
              <span class="size-5 rounded flex items-center justify-center shrink-0 text-text-muted">
                <span class="material-symbols-outlined text-[15px] leading-none select-none inline-block">
                  {{ policy.icon }}
                </span>
              </span>
              <span class="text-sm font-medium text-text-main">
                {{ policy.title }}
              </span>
              <span
                v-if="policy.recommended"
                class="text-[10px] uppercase tracking-wide font-semibold text-primary bg-brand-500/10 px-1.5 py-0.5 rounded"
              >
                Recommended
              </span>
            </div>
            <Badge :variant="policy.badgeVariant" size="sm">
              {{ policy.badge }}
            </Badge>
          </div>

          <p class="text-xs text-text-muted mt-1.5 pl-6 leading-relaxed">
            {{ policy.desc }}
          </p>

          <div
            v-if="policy.id === 'custom' && selectedPolicy === policy.id"
            class="mt-3 pl-6 pt-3 border-t border-border/40 flex flex-col gap-2.5"
            @click.stop
          >
            <div class="flex items-center justify-between text-xs">
              <span class="font-medium text-text-muted">Switch Confidence Threshold:</span>
              <span class="font-mono font-semibold text-primary text-sm">{{ threshold }}%</span>
            </div>

            <input
              v-model.number="threshold"
              type="range"
              aria-label="Switch confidence threshold"
              min="50"
              max="95"
              step="1"
              class="w-full accent-primary cursor-pointer h-1.5 bg-black/10 dark:bg-white/10 rounded-lg appearance-none"
            />

            <div class="flex items-center gap-1.5 pt-1">
              <span class="text-[10px] text-text-muted mr-1">Presets:</span>
              <button
                v-for="pct in QUICK_THRESHOLDS"
                :key="pct"
                type="button"
                class="px-2 py-0.5 rounded text-[11px] font-mono transition-colors"
                :class="
                  threshold === pct
                    ? 'bg-brand-500/10 text-primary font-semibold'
                    : 'bg-black/5 dark:bg-white/5 text-text-muted hover:text-text-main'
                "
                @click="threshold = pct"
              >
                {{ pct }}%
              </button>
            </div>
          </div>
        </div>
      </div>

      <div class="rounded-xl border border-brand-500/20 bg-brand-500/[0.03] p-3 text-xs flex items-start gap-2.5">
        <span class="material-symbols-outlined text-primary text-[18px] shrink-0 mt-0.5">
          bolt
        </span>
        <div class="text-text-muted leading-relaxed">
          <span class="font-medium text-text-main">Prompt Cache Benefits: </span>
          Retaining the same model across session turns keeps upstream prompt caches warm,
          reducing input token costs by up to <strong class="text-text-main">90%</strong> and
          cutting latency in half (Claude Prompt Cache, DeepSeek KV-cache, Gemini Implicit Cache).
        </div>
      </div>

      <div class="flex items-center justify-end gap-2 pt-2 border-t border-border/40">
        <Button variant="ghost" size="sm" @click="onClose">
          Cancel
        </Button>
        <Button variant="primary" size="sm" @click="handleSave">
          Save Policy
        </Button>
      </div>
    </div>
  </Modal>
</template>

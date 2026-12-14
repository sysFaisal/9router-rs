<!-- ponytail: port 1:1 dari 9router src/shared/components/Tooltip.js. Portal React -> Teleport Vue; posisi fixed + delay 500ms sama. Tidak ada jaringan. slot default = children asal. -->
<script setup>
import { onBeforeUnmount, ref } from "vue";

const SHOW_DELAY_MS = 500;

const props = defineProps({
  text: { type: String, default: undefined },
  position: { type: String, default: "top" },
  color: { type: String, default: undefined },
});

const anchorRef = ref(null);
const timerRef = ref(null);
const tooltipStyle = ref(null);

function clearTimer() {
  if (timerRef.value !== null) {
    window.clearTimeout(timerRef.value);
    timerRef.value = null;
  }
}
function show() {
  const rect = anchorRef.value?.getBoundingClientRect();
  if (!rect) return;
  const midX = rect.left + rect.width / 2;
  const midY = rect.top + rect.height / 2;
  let pos;
  if (props.position === "bottom") pos = { top: rect.bottom + 6, left: midX, transform: "translateX(-50%)" };
  else if (props.position === "left") pos = { right: window.innerWidth - rect.left + 6, top: midY, transform: "translateY(-50%)" };
  else if (props.position === "right") pos = { left: rect.right + 6, top: midY, transform: "translateY(-50%)" };
  else pos = { bottom: window.innerHeight - rect.top + 6, left: midX, transform: "translateX(-50%)" };
  tooltipStyle.value = { position: "fixed", ...pos, ...(props.color ? { backgroundColor: props.color } : {}) };
}
function scheduleShow() {
  clearTimer();
  timerRef.value = window.setTimeout(show, SHOW_DELAY_MS);
}
function hide() {
  clearTimer();
  tooltipStyle.value = null;
}

onBeforeUnmount(clearTimer);
</script>

<template>
  <div
    ref="anchorRef"
    class="relative inline-flex"
    @mouseenter="scheduleShow"
    @mouseleave="hide"
    @focusin="show"
    @focusout="hide"
  >
    <slot />
    <Teleport to="body">
      <div
        v-if="tooltipStyle && text"
        role="tooltip"
        :class="`pointer-events-none z-50 w-max max-w-56 rounded-[10px] border border-white/15 px-2.5 py-1.5 text-[11px] leading-snug text-white whitespace-normal backdrop-blur-xl shadow-[0_10px_30px_-10px_rgba(0,0,0,0.55)] lg-materialize ${color ? '' : 'bg-neutral-900/85'}`"
        :style="tooltipStyle"
      >
        {{ text }}
      </div>
    </Teleport>
  </div>
</template>

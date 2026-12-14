<!-- ponytail: port 1:1 dari 9router src/shared/components/Avatar.js. src memakai backgroundImage; fallback inisial + warna dari nama sama. -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  src: { type: String, default: undefined },
  alt: { type: String, default: "Avatar" },
  name: { type: String, default: undefined },
  size: { type: String, default: "md" },
  className: { type: String, default: undefined },
});

const sizes = {
  xs: "size-6 text-xs",
  sm: "size-8 text-sm",
  md: "size-10 text-base",
  lg: "size-12 text-lg",
  xl: "size-16 text-xl",
};

function getInitials(name) {
  if (!name) return "?";
  const parts = name.split(" ");
  if (parts.length >= 2) {
    return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
  }
  return name.substring(0, 2).toUpperCase();
}

const COLORS = [
  "bg-red-500", "bg-orange-500", "bg-amber-500", "bg-yellow-500", "bg-lime-500",
  "bg-green-500", "bg-emerald-500", "bg-teal-500", "bg-cyan-500", "bg-sky-500",
  "bg-blue-500", "bg-indigo-500", "bg-violet-500", "bg-purple-500", "bg-fuchsia-500",
  "bg-pink-500", "bg-rose-500",
];
function getColorFromName(name) {
  if (!name) return "bg-brand-600";
  return COLORS[name.charCodeAt(0) % COLORS.length];
}

const initials = computed(() => getInitials(props.name));
const colorClass = computed(() => getColorFromName(props.name));
const imageStyle = computed(() => (props.src ? { backgroundImage: `url(${props.src})` } : undefined));
</script>

<template>
  <div
    v-if="src"
    :class="cn('rounded-full bg-cover bg-center bg-no-repeat', 'ring-2 ring-white dark:ring-surface-dark shadow-sm', sizes[size], className)"
    :style="imageStyle"
    role="img"
    :aria-label="alt"
  />
  <div
    v-else
    :class="cn('rounded-full flex items-center justify-center font-semibold text-white', 'ring-2 ring-white dark:ring-surface-dark shadow-sm', sizes[size], colorClass, className)"
    role="img"
    :aria-label="alt"
  >
    {{ initials }}
  </div>
</template>

// ponytail: port dari 9router src/shared/hooks/useCopyToClipboard.js (React hook -> Vue composable).
import { onBeforeUnmount, ref } from "vue";

export function useCopyToClipboard(resetDelay = 2000) {
  const copied = ref(null);
  let timeoutId = null;

  function copy(text, id = "default") {
    const write = async () => {
      if (navigator?.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      } else {
        const textarea = document.createElement("textarea");
        textarea.value = text;
        textarea.style.position = "fixed";
        textarea.style.opacity = "0";
        document.body.appendChild(textarea);
        textarea.select();
        document.execCommand("copy");
        document.body.removeChild(textarea);
      }
    };
    write();
    copied.value = id;
    if (timeoutId) clearTimeout(timeoutId);
    timeoutId = setTimeout(() => { copied.value = null; }, resetDelay);
  }

  onBeforeUnmount(() => { if (timeoutId) clearTimeout(timeoutId); });

  return { copied, copy };
}

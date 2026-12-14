<!-- ponytail: port visual 1:1 dari 9router providers/page.js. Connections kini dari GET /api/connections nyata dan custom nodes dari GET /api/provider-nodes (gagal -> preview lokal, pola providers.rs Leptos); toggle kartu kini PUT /api/connections/{id} per connection dengan rollback lalu refetch. Test-batch asal memanggil API -> tetap disabled no-op (tidak ada hasil sukses palsu). Header search/filter store asal dipakai untuk query/filter lokal persis seperti asal. -->
<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { RouterLink } from "vue-router";
import { storeToRefs } from "pinia";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import Loading from "@/shared/components/Loading.vue";
import Modal from "@/shared/components/Modal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import Toggle from "@/shared/components/Toggle.vue";
import AddCompatibleModal from "./components/AddCompatibleModal.vue";
import { STATUS_FILTER_OPTIONS, matchesStatusFilter } from "./utils.vue";
import { useHeaderFilterStore } from "@/store/headerFilterStore.js";
import { useHeaderSearchStore } from "@/store/headerSearchStore.js";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewOAuthProviders = [
    {id:"antigravity",name:"Antigravity",color:"#F59E0B",textIcon:"AN",priority:20},
    {id:"chatgpt",name:"ChatGPT (plan)",color:"#10A37F",textIcon:"GPT",priority:35},
    {id:"claude",name:"Claude Code",color:"#D97757",textIcon:"CL",priority:10},
    {id:"cline",name:"Cline",color:"#5B9BD5",textIcon:"CL",priority:80,authModes:["oauth"]},
    {id:"clinepass",name:"ClinePass",color:"#5B9BD5",textIcon:"CP",priority:85,authModes:["apikey", "oauth"]},
    {id:"codebuddy-cn",name:"CodeBuddy CN",color:"#006EFF",textIcon:"CO",priority:90,authModes:["oauth", "apikey"]},
    {id:"codebuddy-intl",name:"CodeBuddy",color:"#006EFF",textIcon:"CO",priority:90,authModes:["oauth", "apikey"]},
    {id:"codex",name:"OpenAI Codex",color:"#3B82F6",textIcon:"CO",priority:30},
    {id:"cursor",name:"Cursor IDE",color:"#00D4AA",textIcon:"CU",priority:50},
    {id:"github",name:"GitHub Copilot",color:"#333333",textIcon:"GI",priority:40},
    {id:"glm",name:"Zai GLM Coding",color:"#2563EB",textIcon:"GL",priority:140,authModes:["oauth", "apikey"]},
    {id:"google-ai-plan",name:"Google AI Ultra",color:"#4285F4",textIcon:"GO",priority:20},
    {id:"grok-cli",name:"Grok CLI (Grok Build)",color:"#1DA1F2",textIcon:"GC",priority:275,authModes:["oauth"]},
    {id:"kilocode",name:"Kilo Code",color:"#FF6B35",textIcon:"KC",priority:70},
    {id:"kimi",name:"Kimi",color:"#1E3A8A",textIcon:"KM",priority:170,authModes:["oauth", "apikey"]},
    {id:"minimax-code-global",name:"MiniMax Code (Global)",color:"#FF4D4F",textIcon:"MM",priority:80,authModes:["oauth"]},
    {id:"minimax-code",name:"MiniMax Code",color:"#FF4D4F",textIcon:"MM",priority:80,authModes:["oauth"]},
    {id:"muse",name:"Muse (Meta Model API)",color:"#0866FF",textIcon:"MU",priority:120,authModes:["oauth", "apikey"]},
    {id:"qoder-cn",name:"Qoder CN",color:"#EC4899",textIcon:"QO",priority:30,authModes:["oauth", "apikey"]},
    {id:"qoder",name:"Qoder",color:"#EC4899",textIcon:"QO",priority:30,authModes:["oauth", "apikey"]},
    {id:"trae",name:"Trae",color:"#FF6A00",textIcon:"TR",priority:999,authModes:["oauth"]},
    {id:"windsurf",name:"Windsurf",color:"#14B8A6",textIcon:"WI",priority:999,authModes:["oauth", "apikey"]},
    {id:"grok-tts",name:"xAI (Grok)",color:"#1DA1F2",textIcon:"XA",priority:280,authModes:["oauth", "apikey"]},
    {id:"xiaomi-mimo",name:"Xiaomi MiMo",color:"#FF6900",textIcon:"XM",priority:290,authModes:["oauth", "apikey"]},
    {id:"zed",name:"Zed",color:"#A855F7",textIcon:"ZE",priority:999}
  ];
const previewFreeProviders = [
    {id:"gemini-cli",name:"Gemini CLI",color:"#4285F4",textIcon:"GE",priority:20},
    {id:"kiro",name:"Kiro AI",color:"#FF6B35",textIcon:"KI",priority:10},
    {id:"opencode",name:"OpenCode Free",color:"#E87040",textIcon:"OC",priority:40,noAuth:true}
  ];
const previewFreeTierProviders = [
    {id:"agnes",name:"Agnes AI",color:"#7C3AED",textIcon:"AG",priority:120},
    {id:"api-airforce",name:"API.airforce",color:"#0EA5E9",textIcon:"AF",priority:999,authModes:["apikey"]},
    {id:"bazaarlink",name:"Bazaarlink",color:"#DC2626",textIcon:"BZ",priority:999,authModes:["apikey"]},
    {id:"byteplus",name:"BytePlus ModelArk",color:"#2563EB",textIcon:"BP",priority:70},
    {id:"cloudflare-ai",name:"Cloudflare",color:"#F38020",textIcon:"CF",priority:60,authModes:["apikey"]},
    {id:"gemini",name:"Gemini",color:"#4285F4",textIcon:"GE",priority:50,authModes:["apikey"]},
    {id:"kilo-gateway",name:"Kilo Gateway",color:"#8B5CF6",textIcon:"KG",priority:999,authModes:["apikey"]},
    {id:"kimchi",name:"Kimchi",color:"#FF521D",textIcon:"KC",priority:95,authModes:["oauth", "apikey"]},
    {id:"nous",name:"Nous Research",color:"#7C3AED",textIcon:"NR",priority:65,authModes:["oauth", "apikey"]},
    {id:"nvidia",name:"NVIDIA NIM",color:"#76B900",textIcon:"NV",priority:20,authModes:["apikey"]},
    {id:"ollama",name:"Ollama Cloud",color:"#ffffffff",textIcon:"OL",priority:30,authModes:["apikey"]},
    {id:"openrouter",name:"OpenRouter",color:"#F97316",textIcon:"OR",priority:10,authModes:["apikey"]},
    {id:"poolside",name:"Poolside",color:"#0EA5E9",textIcon:"PS",priority:60,authModes:["apikey"]},
    {id:"vertex",name:"Vertex AI",color:"#4285F4",textIcon:"VX",priority:40}
  ];
const previewApikeyProviders = [
    {id:"alicode-intl",name:"Alibaba Coding",color:"#FF6A00",textIcon:"ALi",priority:10},
    {id:"alicode",name:"Alibaba",color:"#FF6A00",textIcon:"ALi",priority:20},
    {id:"alims-intl",name:"Alibaba Studio",color:"#FF6A00",textIcon:"ALi",priority:11},
    {id:"alitp-intl",name:"Alibaba Token Plan",color:"#FF6A00",textIcon:"ATP",priority:11},
    {id:"anthropic",name:"Anthropic",color:"#D97757",textIcon:"AN",priority:30},
    {id:"atria",name:"Atria Dawn",color:"#C2410C",textIcon:"AD",priority:120},
    {id:"azure",name:"Azure OpenAI",color:"#0078D4",textIcon:"AZ",priority:40},
    {id:"bai",name:"B.AI",color:"#0369A1",textIcon:"BA",priority:120},
    {id:"baidu",name:"Baidu Qianfan",color:"#2932E1",textIcon:"BD",priority:999,authModes:["apikey"]},
    {id:"bedrock-xai",name:"AWS Bedrock (xAI)",color:"#FF9900",textIcon:"BX",priority:999},
    {id:"bedrock",name:"AWS Bedrock",color:"#FF9900",textIcon:"BR",priority:999},
    {id:"blackbox",name:"Blackbox AI",color:"#5B5FEF",textIcon:"BB",priority:50},
    {id:"cerebras",name:"Cerebras",color:"#FF4F00",textIcon:"CB",priority:60},
    {id:"chutes",name:"Chutes AI",color:"#ffffffff",textIcon:"CH",priority:70},
    {id:"cohere",name:"Cohere",color:"#39594D",textIcon:"CO",priority:90},
    {id:"commandcode",name:"Command Code",color:"#000000",textIcon:"CC",priority:100},
    {id:"dahl",name:"Dahl Inference",color:"#1E40AF",textIcon:"DH",priority:120},
    {id:"deeprelay",name:"DeepRelay",color:"#4CC6F2",textIcon:"DR",priority:124,authModes:["apikey"]},
    {id:"deepseek",name:"DeepSeek",color:"#4D6BFE",textIcon:"DS",priority:110},
    {id:"featherless",name:"Featherless",color:"#111827",textIcon:"FL",priority:65},
    {id:"fireworks",name:"Fireworks AI",color:"#7B2EF2",textIcon:"FW",priority:50},
    {id:"glm-cn",name:"GLM (China)",color:"#DC2626",textIcon:"GC",priority:130},
    {id:"groq",name:"Groq",color:"#F55036",textIcon:"GQ",priority:60},
    {id:"hyperbolic",name:"Hyperbolic",color:"#00D4FF",textIcon:"HY",priority:160},
    {id:"llm7",name:"LLM7",color:"#7C3AED",textIcon:"L7",priority:999,authModes:["apikey"]},
    {id:"minimax-cn",name:"Minimax (China)",color:"#DC2626",textIcon:"MC",priority:190},
    {id:"minimax",name:"Minimax Coding",color:"#7C3AED",textIcon:"MM",priority:90},
    {id:"mistral",name:"Mistral",color:"#FF7000",textIcon:"MI",priority:80},
    {id:"morph",name:"Morph",color:"#14B8A6",textIcon:"MP",priority:999,authModes:["apikey"]},
    {id:"nebius",name:"Nebius AI",color:"#6C5CE7",textIcon:"NB",priority:70},
    {id:"ollama-local",name:"Ollama Local",color:"#ffffffff",textIcon:"OL",priority:50},
    {id:"openai",name:"OpenAI",color:"#10A37F",textIcon:"OA",priority:30},
    {id:"opencode-go",name:"OpenCode Go",color:"#E87040",textIcon:"OC",priority:210,authModes:["oauth", "apikey"]},
    {id:"opencode-zen",name:"OpenCode Zen",color:"#E87040",textIcon:"OZ",priority:205,authModes:["oauth", "apikey"]},
    {id:"opendesign-go",name:"OpenDesign Go",color:"#733CEB",textIcon:"OD",priority:118,authModes:["oauth", "apikey"]},
    {id:"perplexity-agent",name:"Perplexity Agent",color:"#20808D",textIcon:"PA",priority:181},
    {id:"perplexity",name:"Perplexity",color:"#20808D",textIcon:"PP",priority:180},
    {id:"qwencloud",name:"QwenCloud",color:"#8B3DFE",textIcon:"QC",priority:118,authModes:["apikey"]},
    {id:"runcrate",name:"Runcrate",color:"#1A2B79",textIcon:"RC",priority:65},
    {id:"sensenova-intl",name:"SenseNova (Intl)",color:"#5B5CE2",textIcon:"SN",priority:999},
    {id:"sensenova",name:"SenseNova",color:"#5B5CE2",textIcon:"SN",priority:999},
    {id:"siliconflow",name:"SiliconFlow",color:"#5B6EF5",textIcon:"SF",priority:250},
    {id:"synthetic",name:"Synthetic",color:"#111827",textIcon:"SY",priority:999,authModes:["apikey"]},
    {id:"tencent",name:"Tencent Hunyuan",color:"#0052D9",textIcon:"HY",priority:999,authModes:["apikey"]},
    {id:"together",name:"Together AI",color:"#0F6FFF",textIcon:"TG",priority:60},
    {id:"tokenharbor",name:"Token Harbor",color:"#0F766E",textIcon:"TH",priority:120},
    {id:"tokenrouter",name:"TokenRouter",color:"#0EA5E9",textIcon:"TR",priority:999},
    {id:"venice",name:"Venice AI",color:"#DC2626",textIcon:"VE",priority:115},
    {id:"vercel-ai-gateway",name:"Vercel AI Gateway",color:"#111827",textIcon:"VG",priority:160},
    {id:"vertex-partner",name:"Vertex Partner",color:"#34A853",textIcon:"VP",priority:260},
    {id:"volcengine-ark",name:"Volcengine Ark",color:"#1677FF",textIcon:"ARK",priority:270},
    {id:"xiaomi-tokenplan",name:"Xiaomi MiMo (Token Plan)",color:"#FF6700",textIcon:"XT",priority:300}
  ];
const previewWebCookieProviders = [
    {id:"deepseek-web",name:"DeepSeek Web",color:"#4D6BFE",textIcon:"DS",priority:220},
    {id:"perplexity-web",name:"Perplexity Web (Pro/Max)",color:"#20808D",textIcon:"PW",priority:220}
  ];

const PREVIEW_OAUTH = Object.fromEntries(previewOAuthProviders.map((p) => [p.id, p]));
const PREVIEW_FREE = Object.fromEntries(previewFreeProviders.map((p) => [p.id, p]));
const PREVIEW_FREE_TIER = Object.fromEntries(previewFreeTierProviders.map((p) => [p.id, p]));
const PREVIEW_APIKEY = Object.fromEntries(previewApikeyProviders.map((p) => [p.id, p]));
const PREVIEW_WEB_COOKIE = Object.fromEntries(previewWebCookieProviders.map((p) => [p.id, p]));

const OPENAI_COMPATIBLE_PREFIX = "openai-compatible-";
const ANTHROPIC_COMPATIBLE_PREFIX = "anthropic-compatible-";
const APIKEY_INITIAL_VISIBLE = 20;

const headerFilterStore = useHeaderFilterStore();
const { value: statusFilter } = storeToRefs(headerFilterStore);
const headerSearchStore = useHeaderSearchStore();
const { query: searchQuery } = storeToRefs(headerSearchStore);

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const connections = ref([
  { id: "conn-claude-1", provider: "claude", authType: "oauth", testStatus: "active", isActive: true },
  { id: "conn-codex-1", provider: "codex", authType: "oauth", testStatus: "active", isActive: true },
  { id: "conn-openai-1", provider: "openai", authType: "apikey", testStatus: "active", isActive: true },
  { id: "conn-gemini-1", provider: "gemini", authType: "apikey", testStatus: "error", isActive: true, lastError: "401 Unauthorized", lastErrorAt: Date.now() - 1000 * 60 * 60 * 3 },
]);
const providerNodes = ref([
  { id: "openai-compatible-prod", name: "OpenAI Compatible (Prod)", type: "openai-compatible", apiType: "chat", prefix: "oc-prod" },
  { id: "anthropic-compatible-prod", name: "Anthropic Compatible (Prod)", type: "anthropic-compatible", prefix: "ac-prod" },
]);

const showAllApikey = ref(false);
const showAddCompatibleModal = ref(false);
const showAddAnthropicCompatibleModal = ref(false);
const testResults = ref(null);
const testingMode = ref(null);

function nonEmpty(v) {
  if (v === null || v === undefined) return false;
  if (typeof v === "string") return !!v.trim();
  if (typeof v === "boolean") return v;
  if (Array.isArray(v)) return v.length > 0;
  if (typeof v === "object") return Object.keys(v).length > 0;
  return true;
}
function connFromApiList(v) {
  const provider = String(v.provider || "").trim();
  if (!provider) return null;
  const ts = String(v.testStatus || "").toLowerCase();
  const status = nonEmpty(v.lastError) || nonEmpty(v.errorCode) || ["error", "expired", "unavailable"].includes(ts) ? "error" : "active";
  return {
    ...v,
    id: String(v.id || ""),
    provider,
    authType: String(v.authType || "").trim().toLowerCase(),
    testStatus: status,
    isActive: v.isActive === undefined || v.isActive === null ? true : v.isActive,
  };
}
async function fetchConnectionsList() {
  try {
    const res = await fetch("/api/connections", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (Array.isArray(data)) connections.value = data.map(connFromApiList).filter(Boolean);
  } catch {
    // ponytail: gagal fetch pertahankan preview lokal (pola Leptos).
  }
}
async function fetchProviderNodes() {
  try {
    const res = await fetch("/api/provider-nodes", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    const items = data && Array.isArray(data.nodes) ? data.nodes : null;
    if (!items) return;
    const nodes = items
      .filter((n) => n && (n.type === "openai-compatible" || n.type === "anthropic-compatible") && String(n.id || "").trim())
      .map((n) => ({ id: String(n.id), name: String(n.name || n.id), type: n.type, apiType: n.apiType, prefix: n.prefix }));
    if (nodes.length) providerNodes.value = nodes;
  } catch {
    // ponytail: gagal fetch pertahankan preview lokal.
  }
}
onMounted(() => {
  headerSearchStore.register("Search providers...");
  headerFilterStore.register(STATUS_FILTER_OPTIONS, "all");
  fetchConnectionsList();
  fetchProviderNodes();
});
onBeforeUnmount(() => {
  headerSearchStore.unregister();
  headerFilterStore.unregister();
});

function getRelativeTime(ts) {
  const diff = Date.now() - new Date(ts).getTime();
  const mins = Math.floor(diff / 60000);
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  return `${Math.floor(hours / 24)}d ago`;
}
function getErrorCode(message) {
  if (!message) return null;
  const m = String(message).match(/(401|403|429|500|502|503|504)/);
  return m ? m[1] : null;
}
function getConnectionErrorTag(connection) {
  if (!connection) return null;
  const explicitType = connection.lastErrorType;
  if (explicitType === "runtime_error") return "RUNTIME";
  if (explicitType === "upstream_auth_error" || explicitType === "auth_missing" || explicitType === "token_refresh_failed" || explicitType === "token_expired") return "AUTH";
  if (explicitType === "upstream_rate_limited") return "429";
  if (explicitType === "upstream_unavailable") return "5XX";
  if (explicitType === "network_error") return "NET";
  const numericCode = Number(connection.errorCode);
  if (Number.isFinite(numericCode) && numericCode >= 400) return String(numericCode);
  const fromMessage = getErrorCode(connection.lastError);
  if (fromMessage === "401" || fromMessage === "403") return "AUTH";
  if (fromMessage && fromMessage !== "ERR") return fromMessage;
  const msg = (connection.lastError || "").toLowerCase();
  if (msg.includes("runtime") || msg.includes("not runnable") || msg.includes("not installed")) return "RUNTIME";
  if (msg.includes("invalid api key") || msg.includes("token invalid") || msg.includes("revoked") || msg.includes("unauthorized")) return "AUTH";
  return "ERR";
}
function getProviderStats(providerId, authType) {
  const authTypes = Array.isArray(authType) ? authType : [authType];
  const providerConnections = connections.value.filter((c) => c.provider === providerId && authTypes.includes(c.authType));
  const getEffectiveStatus = (conn) => {
    const isCooldown = Object.entries(conn).some(([k, v]) => k.startsWith("modelLock_") && v && new Date(v).getTime() > Date.now());
    return conn.testStatus === "unavailable" && !isCooldown ? "active" : conn.testStatus;
  };
  const connected = providerConnections.filter((c) => {
    const status = getEffectiveStatus(c);
    return status === "active" || status === "success";
  }).length;
  const errorConns = providerConnections.filter((c) => {
    const status = getEffectiveStatus(c);
    return status === "error" || status === "expired" || status === "unavailable";
  });
  const latestError = [...errorConns].sort((a, b) => new Date(b.lastErrorAt || 0) - new Date(a.lastErrorAt || 0))[0];
  return {
    connected,
    error: errorConns.length,
    total: providerConnections.length,
    errorCode: latestError ? getConnectionErrorTag(latestError) : null,
    errorTime: latestError?.lastErrorAt ? getRelativeTime(latestError.lastErrorAt) : null,
    allDisabled: providerConnections.length > 0 && providerConnections.every((c) => c.isActive === false),
  };
}
function matchSearch(name) {
  const q = searchQuery.value.trim();
  if (!q) return true;
  if (!name) return false;
  return name.toLowerCase().includes(q.toLowerCase());
}
function matchStatus(stats, isNoAuth) {
  return matchesStatusFilter(statusFilter.value, stats, isNoAuth);
}
function dualAuthTypes(info, key) {
  if (key === "kiro") return ["oauth", "apikey", "api_key"];
  const modes = info?.authModes;
  if (!Array.isArray(modes)) {
    return (key in PREVIEW_FREE_TIER || key in PREVIEW_APIKEY) ? ["oauth", "apikey", "api_key"] : "oauth";
  }
  if (!modes.includes("apikey")) return "oauth";
  return ["oauth", "apikey", "api_key"];
}
function sortEntries(entries, authType) {
  return [...entries].sort(([ka, a], [kb, b]) => {
    const pa = a.priority ?? 999;
    const pb = b.priority ?? 999;
    if (pa !== pb) return pa - pb;
    const ca = getProviderStats(ka, authType).connected > 0 ? 1 : 0;
    const cb = getProviderStats(kb, authType).connected > 0 ? 1 : 0;
    if (ca !== cb) return cb - ca;
    return (a.name || "").localeCompare(b.name || "");
  });
}
// Test All nyata POST /api/providers/test-batch (kontrak asal handleBatchTest); gagal jaringan -> {error} apa adanya, tanpa hasil palsu.
async function handleBatchTest(mode, providerId = null) {
  if (testingMode.value) return;
  testingMode.value = mode === "provider" ? providerId : mode;
  testResults.value = null;
  try {
    const res = await fetch("/api/providers/test-batch", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ mode, providerId }),
    });
    const data = await res.json().catch(() => ({}));
    testResults.value = res.ok ? data : { error: data.error || "Test request failed" };
  } catch {
    testResults.value = { error: "Test request failed" };
  } finally {
    testingMode.value = null;
  }
}
async function handleToggleProvider(providerId, authType, newActive) {
  const authTypes = Array.isArray(authType) ? authType : [authType];
  const targets = connections.value.filter((c) => c.provider === providerId && authTypes.includes(c.authType) && c.id);
  const snapshot = [...connections.value];
  connections.value = connections.value.map((c) =>
    c.provider === providerId && authTypes.includes(c.authType) ? { ...c, isActive: newActive } : c,
  );
  if (!targets.length) return;
  for (const c of targets) {
    try {
      const res = await fetch(`/api/connections/${encodeURIComponent(c.id)}`, {
        method: "PUT",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ isActive: newActive }),
      });
      if (!res.ok) throw new Error("toggle failed");
    } catch {
      connections.value = snapshot;
      return;
    }
  }
  fetchConnectionsList();
}
function noop() {}

const compatibleProviders = computed(() =>
  providerNodes.value
    .filter((node) => node.type === "openai-compatible")
    .map((node) => ({ id: node.id, name: node.name || "OpenAI Compatible", color: "#10A37F", textIcon: "OC", apiType: node.apiType }))
    .filter((p) => matchSearch(p.name) && matchStatus(getProviderStats(p.id, "apikey"), false)),
);
const anthropicCompatibleProviders = computed(() =>
  providerNodes.value
    .filter((node) => node.type === "anthropic-compatible")
    .map((node) => ({ id: node.id, name: node.name || "Anthropic Compatible", color: "#D97757", textIcon: "AC" }))
    .filter((p) => matchSearch(p.name) && matchStatus(getProviderStats(p.id, "apikey"), false)),
);
const oauthEntries = computed(() =>
  sortEntries(
    Object.entries(PREVIEW_OAUTH).filter(([key, info]) => matchSearch(info.name) && matchStatus(getProviderStats(key, dualAuthTypes(info, key)), info.noAuth)),
    "oauth",
  ),
);
const freeEntries = computed(() =>
  Object.entries(PREVIEW_FREE)
    .filter(([key, info]) => matchSearch(info.name) && matchStatus(getProviderStats(key, dualAuthTypes(info, key)), info.noAuth))
    .sort(([, a], [, b]) => (b.noAuth ? 1 : 0) - (a.noAuth ? 1 : 0)),
);
const freeTierEntries = computed(() =>
  Object.entries(PREVIEW_FREE_TIER)
    .filter(([key, info]) => matchSearch(info.name) && matchStatus(getProviderStats(key, dualAuthTypes(info, key)), info.noAuth))
    .sort(([ka, a], [kb, b]) => {
      const pa = a.priority ?? 999;
      const pb = b.priority ?? 999;
      if (pa !== pb) return pa - pb;
      const noAuthDiff = (b.noAuth ? 1 : 0) - (a.noAuth ? 1 : 0);
      if (noAuthDiff !== 0) return noAuthDiff;
      return (a.name || "").localeCompare(b.name || "");
    }),
);
const apikeyEntries = computed(() =>
  Object.entries(PREVIEW_APIKEY)
    .filter(([key, info]) => matchSearch(info.name) && matchStatus(getProviderStats(key, "apikey"), info.noAuth))
    .sort(([ka, a], [kb, b]) => {
      const ca = getProviderStats(ka, "apikey").total > 0 ? 0 : 1;
      const cb = getProviderStats(kb, "apikey").total > 0 ? 0 : 1;
      if (ca !== cb) return ca - cb;
      return (a.name || "").localeCompare(b.name || "");
    }),
);
const webCookieEntries = computed(() =>
  Object.entries(PREVIEW_WEB_COOKIE)
    .filter(([key, info]) => matchSearch(info.name) && matchStatus(getProviderStats(key, "cookie"), info.noAuth))
    .sort(([ka, a], [kb, b]) => {
      const ca = getProviderStats(ka, "cookie").total > 0 ? 0 : 1;
      const cb = getProviderStats(kb, "cookie").total > 0 ? 0 : 1;
      if (ca !== cb) return ca - cb;
      return (a.name || "").localeCompare(b.name || "");
    }),
);
const isApikeySearching = computed(() => !!searchQuery.value.trim() || statusFilter.value !== "all");
const visibleApikeyEntries = computed(() =>
  isApikeySearching.value || showAllApikey.value ? apikeyEntries.value : apikeyEntries.value.slice(0, APIKEY_INITIAL_VISIBLE),
);
const hiddenApikeyCount = computed(() => apikeyEntries.value.length - APIKEY_INITIAL_VISIBLE);
const hasAnyResult = computed(() =>
  oauthEntries.value.length > 0 || freeEntries.value.length > 0 || freeTierEntries.value.length > 0 ||
  apikeyEntries.value.length > 0 || webCookieEntries.value.length > 0 ||
  compatibleProviders.value.length > 0 || anthropicCompatibleProviders.value.length > 0,
);
function statsFor(providerId, authType) { return getProviderStats(providerId, authType); }
function providerKey(entry) { return entry[0]; }
function providerInfo(entry) { return entry[1]; }
function getIconPath(provider) {
  const isCompatible = provider.id.startsWith(OPENAI_COMPATIBLE_PREFIX);
  const isAnthropicCompatible = provider.id.startsWith(ANTHROPIC_COMPATIBLE_PREFIX);
  if (isCompatible && provider.apiType) return provider.apiType === "responses" ? "/providers/oai-r.png" : "/providers/oai-cc.png";
  if (isAnthropicCompatible) return "/providers/anthropic-m.png";
  return `/providers/${provider.id}.png`;
}
function iconBg(provider) {
  return provider.color?.length > 7 ? provider.color : `${provider.color}15`;
}
</script>

<template>
  <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
    <div v-if="!hasAnyResult" class="text-center py-8 border border-dashed border-border rounded-xl">
      <span class="material-symbols-outlined text-[32px] text-text-muted mb-2">search_off</span>
      <p class="text-text-muted text-sm">No providers match your search or filters</p>
    </div>

    <!-- Custom Providers (OpenAI/Anthropic Compatible) — dynamic -->
    <div class="flex flex-col gap-4">
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <h2 class="text-lg sm:text-xl font-semibold flex items-center gap-2 leading-tight">Custom Providers</h2>
        <div class="grid grid-cols-1 gap-2 sm:flex sm:w-auto">
          <Button size="sm" icon="add" class-name="w-full sm:w-auto" @click="showAddAnthropicCompatibleModal = true">
            Add Anthropic Compatible
          </Button>
          <Button size="sm" variant="secondary" icon="add" class-name="w-full sm:w-auto" @click="showAddCompatibleModal = true">
            Add OpenAI Compatible
          </Button>
        </div>
      </div>
      <div
        v-if="compatibleProviders.length === 0 && anthropicCompatibleProviders.length === 0"
        class="flex items-center justify-center gap-2 py-2 border border-dashed border-border rounded-xl text-text-muted text-sm"
      >
        <span class="material-symbols-outlined text-[18px]">extension</span>
        <span>No custom providers</span>
      </div>
      <div v-else class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">
        <div v-for="info in [...compatibleProviders, ...anthropicCompatibleProviders]" :key="info.id" class="group relative min-w-0">
          <RouterLink :to="`/dashboard/providers/${info.id}`" class="block">
            <Card padding="xs" :class-name="`h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${statsFor(info.id, 'apikey').allDisabled ? 'opacity-50' : ''}`">
              <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                <div class="flex min-w-0 items-center gap-3">
                  <div class="size-8 shrink-0 rounded-lg flex items-center justify-center" :style="{ backgroundColor: iconBg(info) }">
                    <ProviderIcon :src="getIconPath(info)" :alt="info.name" :size="30" class-name="object-contain rounded-lg max-w-[30px] max-h-[30px]" :fallback-text="info.textIcon || info.id.slice(0, 2).toUpperCase()" :fallback-color="info.color" />
                  </div>
                  <div class="min-w-0">
                    <h3 class="truncate font-semibold">{{ info.name }}</h3>
                    <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                      <Badge v-if="statsFor(info.id, 'apikey').allDisabled" variant="default" size="sm">
                        <span class="flex items-center gap-1"><span class="material-symbols-outlined text-[12px]">pause_circle</span>Disabled</span>
                      </Badge>
                      <template v-else>
                        <Badge v-if="statsFor(info.id, 'apikey').connected > 0" variant="success" size="sm" dot>{{ statsFor(info.id, 'apikey').connected }} Connected</Badge>
                        <Badge v-if="statsFor(info.id, 'apikey').error > 0" variant="error" size="sm" dot>{{ statsFor(info.id, 'apikey').errorCode ? `${statsFor(info.id, 'apikey').error} Error (${statsFor(info.id, 'apikey').errorCode})` : `${statsFor(info.id, 'apikey').error} Error` }}</Badge>
                        <span v-if="statsFor(info.id, 'apikey').connected === 0 && statsFor(info.id, 'apikey').error === 0" class="text-text-muted">No connections</span>
                        <Badge variant="default" size="sm">{{ info.id.startsWith(OPENAI_COMPATIBLE_PREFIX) ? (info.apiType === 'responses' ? 'Responses' : 'Chat') : 'Messages' }}</Badge>
                        <span v-if="statsFor(info.id, 'apikey').errorTime" class="text-text-muted">{{ statsFor(info.id, 'apikey').errorTime }}</span>
                      </template>
                    </div>
                  </div>
                </div>
              </div>
            </Card>
          </RouterLink>
          <div v-if="statsFor(info.id, 'apikey').total > 0" class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle size="sm" :checked="!statsFor(info.id, 'apikey').allDisabled" :title="statsFor(info.id, 'apikey').allDisabled ? 'Enable provider' : 'Disable provider'" @change="(next) => handleToggleProvider(info.id, 'apikey', next)" />
          </div>
        </div>
      </div>
    </div>

    <!-- OAuth Providers -->
    <div v-if="oauthEntries.length > 0" class="flex flex-col gap-4">
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <h2 class="text-lg sm:text-xl font-semibold flex items-center gap-2 leading-tight">OAuth Providers</h2>
                <Button size="sm" variant="secondary" icon="play_arrow" :loading="testingMode === 'oauth'" :disabled="!!testingMode" class-name="w-full sm:w-auto" title="Test all OAuth connections" aria-label="Test all OAuth connections" @click="handleBatchTest('oauth')">
          {{ testingMode === 'oauth' ? 'Testing...' : 'Test All' }}
        </Button>
      </div>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">
        <div v-for="[key, info] in oauthEntries" :key="key" class="group relative min-w-0">
          <RouterLink :to="`/dashboard/providers/${key}`" class="block">
            <Card padding="xs" :class-name="`h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${statsFor(key, dualAuthTypes(info, key)).allDisabled ? 'opacity-50' : ''}`">
              <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                <div class="flex min-w-0 items-center gap-3">
                  <div class="size-8 shrink-0 rounded-lg flex items-center justify-center" :style="{ backgroundColor: iconBg(info) }">
                    <ProviderIcon :src="getIconPath(info)" :alt="info.name" :size="30" class-name="object-contain rounded-lg max-w-[32px] max-h-[32px]" :fallback-text="info.textIcon || info.id.slice(0, 2).toUpperCase()" :fallback-color="info.color" />
                  </div>
                  <div class="min-w-0">
                    <h3 class="truncate font-semibold">{{ info.name }}</h3>
                    <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                      <Badge v-if="statsFor(key, dualAuthTypes(info, key)).allDisabled" variant="default" size="sm">
                        <span class="flex items-center gap-1"><span class="material-symbols-outlined text-[12px]">pause_circle</span>Disabled</span>
                      </Badge>
                      <Badge v-else-if="!!info.noAuth" variant="success" size="sm" dot>Ready</Badge>
                      <template v-else>
                        <Badge v-if="statsFor(key, dualAuthTypes(info, key)).connected > 0" variant="success" size="sm" dot>{{ statsFor(key, dualAuthTypes(info, key)).connected }} Connected</Badge>
                        <Badge v-if="statsFor(key, dualAuthTypes(info, key)).error > 0" variant="error" size="sm" dot>{{ statsFor(key, dualAuthTypes(info, key)).errorCode ? `${statsFor(key, dualAuthTypes(info, key)).error} Error (${statsFor(key, dualAuthTypes(info, key)).errorCode})` : `${statsFor(key, dualAuthTypes(info, key)).error} Error` }}</Badge>
                        <span v-if="statsFor(key, dualAuthTypes(info, key)).connected === 0 && statsFor(key, dualAuthTypes(info, key)).error === 0" class="text-text-muted">No connections</span>
                        <span v-if="statsFor(key, dualAuthTypes(info, key)).errorTime" class="text-text-muted">{{ statsFor(key, dualAuthTypes(info, key)).errorTime }}</span>
                      </template>
                    </div>
                  </div>
                </div>
              </div>
            </Card>
          </RouterLink>
          <div v-if="statsFor(key, dualAuthTypes(info, key)).total > 0" class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle size="sm" :checked="!statsFor(key, dualAuthTypes(info, key)).allDisabled" :title="statsFor(key, dualAuthTypes(info, key)).allDisabled ? 'Enable provider' : 'Disable provider'" @change="(next) => handleToggleProvider(key, dualAuthTypes(info, key), next)" />
          </div>
        </div>
      </div>
    </div>

    <!-- Free Tier Providers -->
    <div v-if="freeEntries.length > 0 || freeTierEntries.length > 0" class="flex flex-col gap-4">
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <h2 class="text-lg sm:text-xl font-semibold flex items-center gap-2 leading-tight">Free Tier Providers</h2>
                <Button size="sm" variant="secondary" icon="play_arrow" :loading="testingMode === 'free'" :disabled="!!testingMode" class-name="w-full sm:w-auto" title="Test all Free connections" aria-label="Test all Free provider connections" @click="handleBatchTest('free')">
          {{ testingMode === 'free' ? 'Testing...' : 'Test All' }}
        </Button>
      </div>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">
        <div v-for="[key, info] in freeEntries" :key="key" class="group relative min-w-0">
          <RouterLink :to="`/dashboard/providers/${key}`" class="block">
            <Card padding="xs" :class-name="`h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${statsFor(key, dualAuthTypes(info, key)).allDisabled ? 'opacity-50' : ''}`">
              <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                <div class="flex min-w-0 items-center gap-3">
                  <div class="size-8 shrink-0 rounded-lg flex items-center justify-center" :style="{ backgroundColor: iconBg(info) }">
                    <ProviderIcon :src="getIconPath(info)" :alt="info.name" :size="30" class-name="object-contain rounded-lg max-w-[32px] max-h-[32px]" :fallback-text="info.textIcon || info.id.slice(0, 2).toUpperCase()" :fallback-color="info.color" />
                  </div>
                  <div class="min-w-0">
                    <h3 class="truncate font-semibold">{{ info.name }}</h3>
                    <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                      <Badge v-if="statsFor(key, dualAuthTypes(info, key)).allDisabled" variant="default" size="sm">
                        <span class="flex items-center gap-1"><span class="material-symbols-outlined text-[12px]">pause_circle</span>Disabled</span>
                      </Badge>
                      <Badge v-else-if="!!info.noAuth" variant="success" size="sm" dot>Ready</Badge>
                      <template v-else>
                        <Badge v-if="statsFor(key, dualAuthTypes(info, key)).connected > 0" variant="success" size="sm" dot>{{ statsFor(key, dualAuthTypes(info, key)).connected }} Connected</Badge>
                        <Badge v-if="statsFor(key, dualAuthTypes(info, key)).error > 0" variant="error" size="sm" dot>{{ statsFor(key, dualAuthTypes(info, key)).errorCode ? `${statsFor(key, dualAuthTypes(info, key)).error} Error (${statsFor(key, dualAuthTypes(info, key)).errorCode})` : `${statsFor(key, dualAuthTypes(info, key)).error} Error` }}</Badge>
                        <span v-if="statsFor(key, dualAuthTypes(info, key)).connected === 0 && statsFor(key, dualAuthTypes(info, key)).error === 0" class="text-text-muted">No connections</span>
                        <span v-if="statsFor(key, dualAuthTypes(info, key)).errorTime" class="text-text-muted">{{ statsFor(key, dualAuthTypes(info, key)).errorTime }}</span>
                      </template>
                    </div>
                  </div>
                </div>
              </div>
            </Card>
          </RouterLink>
          <div v-if="statsFor(key, dualAuthTypes(info, key)).total > 0" class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle size="sm" :checked="!statsFor(key, dualAuthTypes(info, key)).allDisabled" :title="statsFor(key, dualAuthTypes(info, key)).allDisabled ? 'Enable provider' : 'Disable provider'" @change="(next) => handleToggleProvider(key, dualAuthTypes(info, key), next)" />
          </div>
        </div>
        <div v-for="[key, info] in freeTierEntries" :key="key" class="group relative min-w-0">
          <RouterLink :to="`/dashboard/providers/${key}`" class="block">
            <Card padding="xs" :class-name="`h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${statsFor(key, dualAuthTypes(info, key)).allDisabled ? 'opacity-50' : ''}`">
              <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                <div class="flex min-w-0 items-center gap-3">
                  <div class="size-8 shrink-0 rounded-lg flex items-center justify-center" :style="{ backgroundColor: iconBg(info) }">
                    <ProviderIcon :src="getIconPath(info)" :alt="info.name" :size="30" class-name="object-contain rounded-lg max-w-[30px] max-h-[30px]" :fallback-text="info.textIcon || info.id.slice(0, 2).toUpperCase()" :fallback-color="info.color" />
                  </div>
                  <div class="min-w-0">
                    <h3 class="truncate font-semibold">{{ info.name }}</h3>
                    <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                      <Badge v-if="statsFor(key, dualAuthTypes(info, key)).allDisabled" variant="default" size="sm">
                        <span class="flex items-center gap-1"><span class="material-symbols-outlined text-[12px]">pause_circle</span>Disabled</span>
                      </Badge>
                      <template v-else>
                        <Badge v-if="statsFor(key, dualAuthTypes(info, key)).connected > 0" variant="success" size="sm" dot>{{ statsFor(key, dualAuthTypes(info, key)).connected }} Connected</Badge>
                        <Badge v-if="statsFor(key, dualAuthTypes(info, key)).error > 0" variant="error" size="sm" dot>{{ statsFor(key, dualAuthTypes(info, key)).errorCode ? `${statsFor(key, dualAuthTypes(info, key)).error} Error (${statsFor(key, dualAuthTypes(info, key)).errorCode})` : `${statsFor(key, dualAuthTypes(info, key)).error} Error` }}</Badge>
                        <span v-if="statsFor(key, dualAuthTypes(info, key)).connected === 0 && statsFor(key, dualAuthTypes(info, key)).error === 0" class="text-text-muted">No connections</span>
                        <span v-if="statsFor(key, dualAuthTypes(info, key)).errorTime" class="text-text-muted">{{ statsFor(key, dualAuthTypes(info, key)).errorTime }}</span>
                      </template>
                    </div>
                  </div>
                </div>
              </div>
            </Card>
          </RouterLink>
          <div v-if="statsFor(key, dualAuthTypes(info, key)).total > 0" class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle size="sm" :checked="!statsFor(key, dualAuthTypes(info, key)).allDisabled" :title="statsFor(key, dualAuthTypes(info, key)).allDisabled ? 'Enable provider' : 'Disable provider'" @change="(next) => handleToggleProvider(key, dualAuthTypes(info, key), next)" />
          </div>
        </div>
      </div>
    </div>

    <!-- API Key Providers — fixed list -->
    <div v-if="apikeyEntries.length > 0" class="flex flex-col gap-4">
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <h2 class="text-lg sm:text-xl font-semibold flex items-center gap-2 leading-tight">API Key Providers</h2>
                <Button size="sm" variant="secondary" icon="play_arrow" :loading="testingMode === 'apikey'" :disabled="!!testingMode" class-name="w-full sm:w-auto" title="Test all API Key connections" aria-label="Test all API Key connections" @click="handleBatchTest('apikey')">
          {{ testingMode === 'apikey' ? 'Testing...' : 'Test All' }}
        </Button>
      </div>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 sm:gap-4 lg:grid-cols-3 xl:grid-cols-4">
        <div v-for="[key, info] in visibleApikeyEntries" :key="key" class="group relative min-w-0">
          <RouterLink :to="`/dashboard/providers/${key}`" class="block">
            <Card padding="xs" :class-name="`h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${statsFor(key, 'apikey').allDisabled ? 'opacity-50' : ''}`">
              <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                <div class="flex min-w-0 items-center gap-3">
                  <div class="size-8 shrink-0 rounded-lg flex items-center justify-center" :style="{ backgroundColor: iconBg(info) }">
                    <ProviderIcon :src="getIconPath(info)" :alt="info.name" :size="30" class-name="object-contain rounded-lg max-w-[30px] max-h-[30px]" :fallback-text="info.textIcon || info.id.slice(0, 2).toUpperCase()" :fallback-color="info.color" />
                  </div>
                  <div class="min-w-0">
                    <h3 class="truncate font-semibold">{{ info.name }}</h3>
                    <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                      <Badge v-if="statsFor(key, 'apikey').allDisabled" variant="default" size="sm">
                        <span class="flex items-center gap-1"><span class="material-symbols-outlined text-[12px]">pause_circle</span>Disabled</span>
                      </Badge>
                      <template v-else>
                        <Badge v-if="statsFor(key, 'apikey').connected > 0" variant="success" size="sm" dot>{{ statsFor(key, 'apikey').connected }} Connected</Badge>
                        <Badge v-if="statsFor(key, 'apikey').error > 0" variant="error" size="sm" dot>{{ statsFor(key, 'apikey').errorCode ? `${statsFor(key, 'apikey').error} Error (${statsFor(key, 'apikey').errorCode})` : `${statsFor(key, 'apikey').error} Error` }}</Badge>
                        <span v-if="statsFor(key, 'apikey').connected === 0 && statsFor(key, 'apikey').error === 0" class="text-text-muted">No connections</span>
                        <span v-if="statsFor(key, 'apikey').errorTime" class="text-text-muted">{{ statsFor(key, 'apikey').errorTime }}</span>
                      </template>
                    </div>
                  </div>
                </div>
              </div>
            </Card>
          </RouterLink>
          <div v-if="statsFor(key, 'apikey').total > 0" class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle size="sm" :checked="!statsFor(key, 'apikey').allDisabled" :title="statsFor(key, 'apikey').allDisabled ? 'Enable provider' : 'Disable provider'" @change="(next) => handleToggleProvider(key, 'apikey', next)" />
          </div>
        </div>
        <div v-for="[key, info] in webCookieEntries" :key="key" class="group relative min-w-0">
          <RouterLink :to="`/dashboard/providers/${key}`" class="block">
            <Card padding="xs" :class-name="`h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${statsFor(key, 'cookie').allDisabled ? 'opacity-50' : ''}`">
              <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                <div class="flex min-w-0 items-center gap-3">
                  <div class="size-8 shrink-0 rounded-lg flex items-center justify-center" :style="{ backgroundColor: iconBg(info) }">
                    <ProviderIcon :src="getIconPath(info)" :alt="info.name" :size="30" class-name="object-contain rounded-lg max-w-[30px] max-h-[30px]" :fallback-text="info.textIcon || info.id.slice(0, 2).toUpperCase()" :fallback-color="info.color" />
                  </div>
                  <div class="min-w-0">
                    <h3 class="truncate font-semibold">{{ info.name }}</h3>
                    <div class="flex min-w-0 items-center gap-1.5 text-xs flex-wrap">
                      <Badge v-if="statsFor(key, 'cookie').allDisabled" variant="default" size="sm">
                        <span class="flex items-center gap-1"><span class="material-symbols-outlined text-[12px]">pause_circle</span>Disabled</span>
                      </Badge>
                      <template v-else>
                        <Badge v-if="statsFor(key, 'cookie').connected > 0" variant="success" size="sm" dot>{{ statsFor(key, 'cookie').connected }} Connected</Badge>
                        <Badge v-if="statsFor(key, 'cookie').error > 0" variant="error" size="sm" dot>{{ statsFor(key, 'cookie').errorCode ? `${statsFor(key, 'cookie').error} Error (${statsFor(key, 'cookie').errorCode})` : `${statsFor(key, 'cookie').error} Error` }}</Badge>
                        <span v-if="statsFor(key, 'cookie').connected === 0 && statsFor(key, 'cookie').error === 0" class="text-text-muted">No connections</span>
                        <span v-if="statsFor(key, 'cookie').errorTime" class="text-text-muted">{{ statsFor(key, 'cookie').errorTime }}</span>
                      </template>
                    </div>
                  </div>
                </div>
              </div>
            </Card>
          </RouterLink>
          <div v-if="statsFor(key, 'cookie').total > 0" class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
            <Toggle size="sm" :checked="!statsFor(key, 'cookie').allDisabled" :title="statsFor(key, 'cookie').allDisabled ? 'Enable provider' : 'Disable provider'" @change="(next) => handleToggleProvider(key, 'cookie', next)" />
          </div>
        </div>
      </div>
      <button
        v-if="!isApikeySearching && !showAllApikey && hiddenApikeyCount > 0"
        type="button"
        class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-primary/40 px-3 py-2.5 text-sm font-medium text-primary transition-colors hover:border-primary hover:bg-primary/5"
        @click="showAllApikey = true"
      >
        <span class="material-symbols-outlined text-[16px]">expand_more</span>
        Show all {{ apikeyEntries.length }} providers
      </button>
    </div>
  </div>

  <AddCompatibleModal variant="openai" :is-open="showAddCompatibleModal" :on-close="() => (showAddCompatibleModal = false)" :on-created="() => { showAddCompatibleModal = false; fetchProviderNodes(); }" />
  <AddCompatibleModal variant="anthropic" :is-open="showAddAnthropicCompatibleModal" :on-close="() => (showAddAnthropicCompatibleModal = false)" :on-created="() => { showAddAnthropicCompatibleModal = false; fetchProviderNodes(); }" />

    <Modal :is-open="!!testResults" title="Test Results" size="xl" @close="testResults = null">
    <div v-if="testResults && testResults.error && !testResults.results" class="text-center py-6">
      <span class="material-symbols-outlined text-red-500 text-[32px] mb-2 block">error</span>
      <p class="text-sm text-red-700 dark:text-red-400">{{ testResults.error }}</p>
    </div>
    <div v-else-if="testResults" class="flex min-w-0 flex-col gap-3">
      <div v-if="testResults.summary" class="flex flex-wrap items-center gap-2 text-xs mb-1 sm:gap-3">
        <span class="text-text-muted">{{ { oauth: 'OAuth', free: 'Free', apikey: 'API Key', provider: 'Provider', all: 'All' }[testResults.mode] || testResults.mode }} Test</span>
        <span class="px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-700 dark:text-emerald-400 font-medium">{{ testResults.summary.passed }} passed</span>
        <span v-if="testResults.summary.failed > 0" class="px-2 py-0.5 rounded bg-red-500/15 text-red-700 dark:text-red-400 font-medium">{{ testResults.summary.failed }} failed</span>
        <span class="text-text-muted sm:ml-auto">{{ testResults.summary.total }} tested</span>
      </div>
      <div
        v-for="(r, i) in testResults.results || []"
        :key="r.connectionId || i"
        class="flex min-w-0 flex-wrap items-center gap-2 rounded-lg bg-black/[0.03] px-3 py-2 text-xs dark:bg-white/[0.03] sm:flex-nowrap"
      >
        <span :class="`material-symbols-outlined text-[16px] ${r.valid ? 'text-emerald-700 dark:text-emerald-400' : 'text-red-700 dark:text-red-400'}`">{{ r.valid ? 'check_circle' : 'error' }}</span>
        <div class="min-w-0 flex-[1_1_160px]">
          <span class="block truncate font-medium sm:inline">{{ r.connectionName }}</span>
          <span class="block truncate text-text-muted sm:ml-1.5 sm:inline">({{ r.provider }})</span>
        </div>
        <span v-if="r.latencyMs !== undefined" class="shrink-0 text-text-muted font-mono tabular-nums">{{ r.latencyMs }}ms</span>
        <span :class="`shrink-0 text-[10px] uppercase font-bold px-1.5 py-0.5 rounded ${r.valid ? 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-400' : 'bg-red-500/15 text-red-700 dark:text-red-400'}`">{{ r.valid ? 'OK' : r.diagnosis?.type || 'ERROR' }}</span>
      </div>
      <div v-if="(testResults.results || []).length === 0" class="text-center py-4 text-text-muted text-sm">No active connections found for this group.</div>
    </div>
  </Modal>
</template>

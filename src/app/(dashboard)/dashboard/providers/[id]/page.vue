<!-- ponytail: port visual 1:1 dari 9router providers/[id]/page.js. Connections kini dari GET /api/connections nyata (gagal -> preview lokal); models/disabled kini nyata GET+POST+DELETE dengan rollback snapshot; toggle aktif kini PUT /api/connections/{id} dengan rollback (pola provider_detail.rs Leptos). Save/delete/test/import/aliases/custom kini nyata (POST /api/providers, DELETE /api/providers/{id}, POST /api/providers/{id}/test, GET+POST+DELETE /api/models/alias|custom, import via GET /api/providers/{id}/models + POST /api/models/custom); fetch nodes/proxy/settings tetap preview lokal kecil; thinking-mode & round-robin strategy & auto-ping save tetap state lokal (tidak ada sukses palsu, tidak ada token tersimpan). Shared OAuthModal/KiroOAuthWrapper/CursorAuthModal/ZedAuthModal/XiaomiMimoAuthModal/IFlowCookieModal/GitLabAuthModal/EditConnectionModal/NoAuthProxyCard dipakai langsung (aliran OAuth di dalamnya non-operasional di slice statis); Select thinking-mode lokal dipertahankan karena styling pill khusus berbeda dari Select shared; file shared tidak diubah. -->
<script setup>
import { computed, ref, watch } from "vue";
import { RouterLink, useRoute, useRouter } from "vue-router";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import Input from "@/shared/components/Input.vue";
import Loading from "@/shared/components/Loading.vue";
import Modal from "@/shared/components/Modal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import Toggle from "@/shared/components/Toggle.vue";
import OAuthModal from "@/shared/components/OAuthModal.vue";
import KiroOAuthWrapper from "@/shared/components/KiroOAuthWrapper.vue";
import CursorAuthModal from "@/shared/components/CursorAuthModal.vue";
import ZedAuthModal from "@/shared/components/ZedAuthModal.vue";
import GitLabAuthModal from "@/shared/components/GitLabAuthModal.vue";
import XiaomiMimoAuthModal from "@/shared/components/XiaomiMimoAuthModal.vue";
import IFlowCookieModal from "@/shared/components/IFlowCookieModal.vue";
import EditConnectionModal from "@/shared/components/EditConnectionModal.vue";
import NoAuthProxyCard from "@/shared/components/NoAuthProxyCard.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";
import AddApiKeyModal from "./AddApiKeyModal.vue";
import AddCustomModelModal from "./AddCustomModelModal.vue";
import AutoPingScheduleModal from "./AutoPingScheduleModal.vue";
import BulkImportCodexModal from "./BulkImportCodexModal.vue";
import BulkImportGrokCliModal from "./BulkImportGrokCliModal.vue";
import CompatibleModelsSection from "./CompatibleModelsSection.vue";
import ConnectionRow from "./ConnectionRow.vue";
import CustomConfigCard from "./CustomConfigCard.vue";
import EditCompatibleNodeModal from "./EditCompatibleNodeModal.vue";
import ModelRow from "./ModelRow.vue";
import MinimaxLeaseButton from "../components/MinimaxLeaseButton.vue";
import WebLoginButton from "../components/WebLoginButton.vue";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
{id:"agnes",name:"Agnes AI",color:"#7C3AED",textIcon:"AG",alias:"agnes",cat:"freeTier",models:[{id:"agnes-2.5-flash",name:"Agnes 2.5 Flash"},{id:"agnes-2.5-pro",name:"Agnes 2.5 Pro"},{id:"agnes-2.5-pro-beta",name:"Agnes 2.5 Pro Beta"},{id:"agnes-3.0-flash",name:"Agnes 3.0 Flash"}]},
{id:"alicode",name:"Alibaba",color:"#FF6A00",textIcon:"ALi",alias:"alicode",cat:"apikey",models:[{id:"qwen3.5-plus",name:"Qwen3.5 Plus"},{id:"kimi-k2.5",name:"Kimi K2.5"},{id:"glm-5",name:"GLM 5"},{id:"MiniMax-M2.5",name:"MiniMax M2.5"},{id:"qwen3-max-2026-01-23",name:"Qwen3 Max"},{id:"qwen3-coder-next",name:"Qwen3 Coder Next"},{id:"qwen3-coder-plus",name:"Qwen3 Coder Plus"},{id:"glm-4.7",name:"GLM 4.7"}]},
{id:"alicode-intl",name:"Alibaba Coding",color:"#FF6A00",textIcon:"ALi",alias:"alicode-intl",cat:"apikey",models:[{id:"qwen3.5-plus",name:"Qwen3.5 Plus"},{id:"kimi-k2.5",name:"Kimi K2.5"},{id:"glm-5",name:"GLM 5"},{id:"MiniMax-M2.5",name:"MiniMax M2.5"},{id:"qwen3-coder-next",name:"Qwen3 Coder Next"},{id:"qwen3-coder-plus",name:"Qwen3 Coder Plus"},{id:"glm-4.7",name:"GLM 4.7"}]},
{id:"alims-intl",name:"Alibaba Studio",color:"#FF6A00",textIcon:"ALi",alias:"alims-intl",cat:"apikey",models:[{id:"qwen3.5-plus",name:"Qwen3.5 Plus"},{id:"kimi-k2.5",name:"Kimi K2.5"},{id:"glm-5",name:"GLM 5"},{id:"MiniMax-M2.5",name:"MiniMax M2.5"},{id:"qwen3-coder-next",name:"Qwen3 Coder Next"},{id:"qwen3-coder-plus",name:"Qwen3 Coder Plus"},{id:"glm-4.7",name:"GLM 4.7"}]},
{id:"alitp-intl",name:"Alibaba Token Plan",color:"#FF6A00",textIcon:"ATP",alias:"alitp-intl",cat:"apikey",models:[{id:"auto",name:"Auto"},{id:"qwen4-max",name:"Qwen4 Max"},{id:"qwen4-max-preview",name:"Qwen4 Max Preview"},{id:"qwen3.8-max",name:"Qwen3.8 Max"},{id:"qwen3.8-max-preview",name:"Qwen3.8 Max Preview"},{id:"qwen3.8-flash",name:"Qwen3.8 Flash"},{id:"qwen3.7-max",name:"Qwen3.7 Max"},{id:"qwen3.7-plus",name:"Qwen3.7 Plus"},{id:"qwen3.6-flash",name:"Qwen3.6 Flash"},{id:"glm-5.3",name:"GLM 5.3"},{id:"glm-5.2",name:"GLM 5.2"},{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek-v4-pro-0813",name:"DeepSeek V4 Pro 0813"},{id:"deepseek-v4-flash-0731",name:"DeepSeek V4 Flash 0731"},{id:"deepseek-v4.1-flash",name:"DeepSeek V4.1 Flash"}]},
{id:"anthropic",name:"Anthropic",color:"#D97757",textIcon:"AN",alias:"anthropic",cat:"apikey",models:[{id:"claude-sonnet-4-20250514",name:"Claude Sonnet 4"},{id:"claude-opus-4-20250514",name:"Claude Opus 4"},{id:"claude-3-5-sonnet-20241022",name:"Claude 3.5 Sonnet"}]},
{id:"antigravity",name:"Antigravity",color:"#F59E0B",textIcon:"AN",alias:"ag",cat:"oauth",models:[{id:"gemini-4-hydrogen-xhigh",name:"Gemini 4 Hydrogen (XHigh)"},{id:"gemini-4-hydrogen-high",name:"Gemini 4 Hydrogen (High)"},{id:"gemini-4-hydrogen-medium",name:"Gemini 4 Hydrogen (Medium)"},{id:"gemini-4-hydrogen-low",name:"Gemini 4 Hydrogen (Low)"},{id:"gemini-4-hydrogen",name:"Gemini 4 Hydrogen"},{id:"gemini-4-carbon-high",name:"Gemini 4 Carbon (High)"},{id:"gemini-4-carbon-medium",name:"Gemini 4 Carbon (Medium)"},{id:"gemini-4-carbon-low",name:"Gemini 4 Carbon (Low)"},{id:"gemini-4-carbon",name:"Gemini 4 Carbon"},{id:"gemini-4-argon-high",name:"Gemini 4 Argon (High)"},{id:"gemini-4-argon-medium",name:"Gemini 4 Argon (Medium)"},{id:"gemini-4-argon-low",name:"Gemini 4 Argon (Low)"},{id:"gemini-4-argon",name:"Gemini 4 Argon"},{id:"gemini-4-neon-xhigh",name:"Gemini 4 Neon (XHigh)"},{id:"gemini-4-neon-high",name:"Gemini 4 Neon (High)"}]},
{id:"api-airforce",name:"API.airforce",color:"#0EA5E9",textIcon:"AF",alias:"af",cat:"freeTier",authModes:["apikey"],models:[{id:"gpt-oss-120b",name:"GPT-OSS 120B (Free)"},{id:"gpt-oss-20b",name:"GPT-OSS 20B (Free)"},{id:"kimi-k2.7-code",name:"Kimi K2.7 Code (Free)"}]},
{id:"assemblyai",name:"AssemblyAI",color:"#0062FF",textIcon:"AA",alias:"assemblyai",cat:"apikey",models:[]},
{id:"atria",name:"Atria Dawn",color:"#C2410C",textIcon:"AD",alias:"atria",cat:"apikey",models:[{id:"Atria-Dawn-Preview",name:"Atria Dawn Preview"}]},
{id:"aws-polly",name:"AWS Polly",color:"#FF9900",textIcon:"PL",alias:"polly",cat:"apikey",models:[{id:"standard",name:"Standard"},{id:"neural",name:"Neural"},{id:"long-form",name:"Long-form"},{id:"generative",name:"Generative"}]},
{id:"azure",name:"Azure OpenAI",color:"#0078D4",textIcon:"AZ",alias:"azure",cat:"apikey",models:[]},
{id:"bai",name:"B.AI",color:"#0369A1",textIcon:"BA",alias:"bai",cat:"apikey",models:[]},
{id:"baidu",name:"Baidu Qianfan",color:"#2932E1",textIcon:"BD",alias:"qianfan",cat:"apikey",authModes:["apikey"],models:[{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"glm-5.2",name:"GLM 5.2"},{id:"glm-5.1",name:"GLM 5.1"},{id:"kimi-k2.6",name:"Kimi K2.6"},{id:"qwen3.5-397b-a17b",name:"Qwen 3.5 397B A17B"},{id:"qwen3.5-27b",name:"Qwen 3.5 27B"}]},
{id:"bazaarlink",name:"Bazaarlink",color:"#DC2626",textIcon:"BZ",alias:"bzl",cat:"freeTier",authModes:["apikey"],models:[{id:"auto:free",name:"Auto Free (Zero Cost)"},{id:"claude-opus-4.7",name:"Claude Opus 4.7"},{id:"claude-sonnet-4.6",name:"Claude Sonnet 4.6"},{id:"claude-haiku-4.5",name:"Claude Haiku 4.5"},{id:"gpt-5.5",name:"GPT-5.5"},{id:"gpt-5.4",name:"GPT-5.4"},{id:"gpt-5.4-mini",name:"GPT-5.4 Mini"},{id:"gpt-5.4-nano",name:"GPT-5.4 Nano"},{id:"grok-4.3",name:"Grok 4.3"},{id:"grok-4.20",name:"Grok 4.20"},{id:"gemini-3.1-pro-preview",name:"Gemini 3.1 Pro"},{id:"gemini-3-flash-preview",name:"Gemini 3 Flash"},{id:"gemini-3.1-flash-lite-preview",name:"Gemini 3.1 Flash Lite"},{id:"kimi-k2.6",name:"Kimi K2.6"},{id:"kimi-k2.5",name:"Kimi K2.5"}]},
{id:"bedrock",name:"AWS Bedrock",color:"#FF9900",textIcon:"BR",alias:"br",cat:"apikey",models:[{id:"us.anthropic.claude-opus-5",name:"Claude Opus 5"},{id:"us.anthropic.claude-sonnet-5",name:"Claude Sonnet 5"},{id:"us.anthropic.claude-fable-5",name:"Claude Fable 5"},{id:"us.anthropic.claude-opus-4-8",name:"Claude Opus 4.8"},{id:"us.anthropic.claude-opus-4-7",name:"Claude Opus 4.7"},{id:"us.anthropic.claude-sonnet-4-6",name:"Claude Sonnet 4.6"},{id:"us.anthropic.claude-opus-4-5-20251101-v1:0",name:"Claude Opus 4.5"},{id:"us.anthropic.claude-sonnet-4-5-20250929-v1:0",name:"Claude Sonnet 4.5"},{id:"us.anthropic.claude-opus-4-1-20250805-v1:0",name:"Claude Opus 4.1"},{id:"us.anthropic.claude-sonnet-4-20250514-v1:0",name:"Claude Sonnet 4"},{id:"us.anthropic.claude-3-haiku-20240307-v1:0",name:"Claude 3 Haiku"}]},
{id:"bedrock-xai",name:"AWS Bedrock (xAI)",color:"#FF9900",textIcon:"BX",alias:"brx",cat:"apikey",models:[{id:"us.xai.grok-4.6",name:"Grok 4.6"},{id:"global.xai.grok-4.6",name:"Grok 4.6 (global)"}]},
{id:"black-forest-labs",name:"Black Forest Labs",color:"#111827",textIcon:"BF",alias:"black-forest-labs",cat:"apikey",models:[]},
{id:"blackbox",name:"Blackbox AI",color:"#5B5FEF",textIcon:"BB",alias:"blackbox",cat:"apikey",models:[{id:"claude-fable-5",name:"Claude Fable 5"},{id:"claude-opus-4.8",name:"Claude Opus 4.8"},{id:"claude-sonnet-4.6",name:"Claude Sonnet 4.6"},{id:"gpt-5.5",name:"GPT-5.5"},{id:"gpt-5.4-pro",name:"GPT-5.4 Pro"},{id:"gpt-5.4",name:"GPT-5.4"},{id:"gpt-5.3-codex",name:"GPT-5.3 Codex"},{id:"gpt-5.4-nano",name:"GPT-5.4 Nano"},{id:"deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"grok-4.3",name:"Grok 4.3"}]},
{id:"brave-search",name:"Brave Search",color:"#FB542B",textIcon:"BR",alias:"brave",cat:"apikey",models:[]},
{id:"byteplus",name:"BytePlus ModelArk",color:"#2563EB",textIcon:"BP",alias:"byteplus",cat:"freeTier",models:[{id:"seed-2-0-pro-260328",name:"Seed 2.0 Pro"},{id:"seed-2-0-code-preview-260328",name:"Seed 2.0 Code Preview"},{id:"seed-2-0-mini-260215",name:"Seed 2.0 Mini"},{id:"seed-2-0-lite-260228",name:"Seed 2.0 Lite"},{id:"kimi-k2-thinking-251104",name:"Kimi K2 Thinking"},{id:"glm-4-7-251222",name:"GLM 4.7"},{id:"gpt-oss-120b-250805",name:"GPT-OSS-120B"}]},
{id:"cerebras",name:"Cerebras",color:"#FF4F00",textIcon:"CB",alias:"cerebras",cat:"apikey",models:[{id:"gpt-oss-120b",name:"GPT OSS 120B"},{id:"zai-glm-4.7",name:"ZAI GLM 4.7"},{id:"llama-3.3-70b",name:"Llama 3.3 70B"},{id:"llama-4-scout-17b-16e-instruct",name:"Llama 4 Scout"},{id:"qwen-3-235b-a22b-instruct-2507",name:"Qwen3 235B A22B"},{id:"qwen-3-32b",name:"Qwen3 32B"}]},
{id:"chatgpt",name:"ChatGPT (plan)",color:"#10A37F",textIcon:"GPT",alias:"cgt",cat:"oauth",models:[{id:"gpt-6.3-astra",name:"GPT 6.3 Astra"},{id:"gpt-6.2-sol",name:"GPT 6.2 Sol"},{id:"gpt-6.2-astra",name:"GPT 6.2 Astra"},{id:"gpt-6.1-sol",name:"GPT 6.1 Sol"},{id:"gpt-6.1-terra",name:"GPT 6.1 Terra"},{id:"gpt-6-sol",name:"GPT 6.0 Sol"},{id:"gpt-6-astra",name:"GPT 6.0 Astra"},{id:"gpt-6-luna",name:"GPT 6.0 Luna"},{id:"gpt-5.6-sol",name:"GPT 5.6 Sol"},{id:"gpt-5.6-terra",name:"GPT 5.6 Terra"},{id:"gpt-5.6-luna",name:"GPT 5.6 Luna"}]},
{id:"chatgpt-web",name:"ChatGPT Web",color:"#10A37F",textIcon:"CG",alias:"chatgpt-web",cat:"webCookie",models:[{id:"gpt-5-6",name:"GPT-5.6 Sol — Instant"},{id:"gpt-5-6-thinking",name:"GPT-5.6 Sol — Thinking"},{id:"gpt-5-6-pro",name:"GPT-5.6 Sol — Pro"},{id:"gpt-5.6-luna-free",name:"GPT-5.6 Luna — Free"},{id:"gpt-5.6-luna-free-thinking",name:"GPT-5.6 Luna — Free Thinking"},{id:"gpt-5-5-instant",name:"GPT-5.5 — Instant"},{id:"gpt-5-5-thinking",name:"GPT-5.5 — Thinking"},{id:"gpt-5-5-pro",name:"GPT-5.5 — Pro"}]},
{id:"chutes",name:"Chutes AI",color:"#ffffffff",textIcon:"CH",alias:"chutes",cat:"apikey",models:[]},
{id:"claude",name:"Claude Code",color:"#D97757",textIcon:"CL",alias:"cc",cat:"oauth",models:[{id:"claude-fable-5-2",name:"Claude Fable 5.2"},{id:"claude-opus-5-5",name:"Claude Opus 5.5"},{id:"claude-opus-5",name:"Claude Opus 5"},{id:"claude-fable-5",name:"Claude Fable 5"},{id:"claude-sonnet-5-5",name:"Claude Sonnet 5.5"},{id:"claude-sonnet-5",name:"Claude Sonnet 5"},{id:"claude-haiku-5-5",name:"Claude Haiku 5.5"},{id:"claude-haiku-4-5-20251001",name:"Claude 4.5 Haiku"}]},
{id:"cline",name:"Cline",color:"#5B9BD5",textIcon:"CL",alias:"cl",cat:"oauth",authModes:["oauth"],models:[{id:"anthropic/claude-opus-4.7",name:"Claude Opus 4.7"},{id:"anthropic/claude-sonnet-4.6",name:"Claude Sonnet 4.6"},{id:"anthropic/claude-opus-4.6",name:"Claude Opus 4.6"},{id:"openai/gpt-5.3-codex",name:"GPT-5.3 Codex"},{id:"openai/gpt-5.4",name:"GPT-5.4"},{id:"google/gemini-3.1-pro-preview",name:"Gemini 3.1 Pro Preview"},{id:"google/gemini-3.1-flash-lite-preview",name:"Gemini 3.1 Flash Lite Preview"},{id:"kwaipilot/kat-coder-pro",name:"KAT Coder Pro"}]},
{id:"clinepass",name:"ClinePass",color:"#5B9BD5",textIcon:"CP",alias:"clinepass",cat:"oauth",authModes:["apikey","oauth"],models:[{id:"cline-pass/glm-5.2",name:"GLM-5.2 (ClinePass)"},{id:"cline-pass/kimi-k2.7-code",name:"Kimi K2.7 Code (ClinePass)"},{id:"cline-pass/kimi-k2.6",name:"Kimi K2.6 (ClinePass)"},{id:"cline-pass/deepseek-v4-pro",name:"DeepSeek V4 Pro (ClinePass)"},{id:"cline-pass/deepseek-v4-flash",name:"DeepSeek V4 Flash (ClinePass)"},{id:"cline-pass/mimo-v2.5",name:"MiMo-V2.5 (ClinePass)"},{id:"cline-pass/mimo-v2.5-pro",name:"MiMo-V2.5-Pro (ClinePass)"},{id:"cline-pass/minimax-m3",name:"MiniMax M3 (ClinePass)"},{id:"cline-pass/qwen3.7-max",name:"Qwen3.7 Max (ClinePass)"},{id:"cline-pass/qwen3.7-plus",name:"Qwen3.7 Plus (ClinePass)"}]},
{id:"cloudflare-ai",name:"Cloudflare",color:"#F38020",textIcon:"CF",alias:"cloudflare-ai",cat:"freeTier",authModes:["apikey"],models:[{id:"@cf/meta/llama-3.1-8b-instruct-awq",name:"Llama 3.1 8B Instruct AWQ"},{id:"@cf/mistralai/mistral-small-3.1-24b-instruct",name:"Mistral Small 3.1 24B Instruct"},{id:"@cf/meta/llama-3.3-70b-instruct-fp8-fast",name:"Llama 3.3 70B Instruct FP8 Fast"},{id:"@cf/meta/llama-4-scout-17b-16e-instruct",name:"Llama 4 Scout 17B Instruct"},{id:"@cf/deepseek-ai/deepseek-v4.1-flash-1017",name:"DeepSeek V4.1 Flash"},{id:"@cf/google/gemma-4-26b-a4b-it",name:"Gemma 4 26B A4B IT"},{id:"@cf/moonshotai/kimi-k2.5",name:"Kimi K2.5"},{id:"@cf/zai-org/glm-4.7-flash",name:"GLM 4.7 Flash"},{id:"@cf/zai-org/glm-5.3",name:"GLM 5.3"},{id:"@cf/openai/gpt-oss-120b",name:"GPT OSS 120B"},{id:"@cf/openai/gpt-oss-20b",name:"GPT OSS 20B"},{id:"@cf/qwen/qwen2.5-coder-32b-instruct",name:"Qwen 2.5 Coder 32B Instruct"},{id:"@cf/qwen/qwen3.8-27b",name:"Qwen 3.8 27B"}]},
{id:"codebuddy-cn",name:"CodeBuddy CN",color:"#006EFF",textIcon:"CO",alias:"cbcn",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"glm-5.2",name:"GLM-5.2"},{id:"glm-5.1",name:"GLM-5.1"},{id:"minimax-m3",name:"MiniMax-M3"},{id:"hy3",name:"Hy3"},{id:"hy4-preview",name:"Hy4-Preview"},{id:"glm-5.3",name:"GLM-5.3"},{id:"glm-5.3-flash",name:"GLM-5.3-Flash"},{id:"kimi-k3-1",name:"Kimi-K3"},{id:"kimi-k2.8-preview",name:"Kimi-K2.8-Preview"},{id:"deepseek-v4-pro",name:"DeepSeek-V4-Pro"},{id:"deepseek-v4.1-flash",name:"DeepSeek-V4.1-Flash"}]},
{id:"codebuddy-intl",name:"CodeBuddy",color:"#006EFF",textIcon:"CO",alias:"cbai",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"glm-5.2",name:"GLM-5.2"},{id:"glm-5.1",name:"GLM-5.1"},{id:"glm-5.0",name:"GLM-5.0"},{id:"glm-5.0-turbo",name:"GLM-5.0-Turbo"},{id:"glm-5v-turbo",name:"GLM-5v-Turbo"},{id:"glm-4.7",name:"GLM-4.7"},{id:"minimax-m3",name:"MiniMax-M3"},{id:"minimax-m2.7",name:"MiniMax-M2.7"},{id:"kimi-k2.7",name:"Kimi-K2.7-Code"},{id:"kimi-k2.6",name:"Kimi-K2.6"},{id:"kimi-k2.5",name:"Kimi-K2.5"},{id:"hy3-preview",name:"Hy3 Preview"},{id:"deepseek-v4-pro",name:"DeepSeek-V4-Pro"},{id:"deepseek-v4.1-flash",name:"DeepSeek-V4.1-Flash"},{id:"deepseek-v3-2-volc",name:"DeepSeek-V3.2"}]},
{id:"codex",name:"OpenAI Codex",color:"#3B82F6",textIcon:"CO",alias:"cx",cat:"oauth",models:[{id:"gpt-6.3-astra",name:"GPT 6.3 Astra"},{id:"gpt-6.3-astra[1m]",name:"GPT 6.3 Astra (extended context)"},{id:"gpt-6.2-sol",name:"GPT 6.2 Sol"},{id:"gpt-6.2-sol[1m]",name:"GPT 6.2 Sol (extended context)"},{id:"gpt-6.2-astra",name:"GPT 6.2 Astra"},{id:"gpt-6.2-astra[1m]",name:"GPT 6.2 Astra (extended context)"},{id:"gpt-6.1-sol",name:"GPT 6.1 Sol"},{id:"gpt-6.1-terra",name:"GPT 6.1 Terra"},{id:"gpt-6-astra",name:"GPT 6.0 Astra"},{id:"gpt-6-astra[1m]",name:"GPT 6.0 Astra (extended context)"},{id:"gpt-6-sol",name:"GPT 6.0 Sol"},{id:"gpt-6-sol[1m]",name:"GPT 6.0 Sol (extended context)"},{id:"gpt-6-luna",name:"GPT 6.0 Luna"},{id:"gpt-6-luna[1m]",name:"GPT 6.0 Luna (extended context)"},{id:"gpt-5.6-sol",name:"GPT 5.6 Sol"}]},
{id:"cohere",name:"Cohere",color:"#39594D",textIcon:"CO",alias:"cohere",cat:"apikey",models:[{id:"command-r-plus-08-2024",name:"Command R+ (Aug 2024)"},{id:"command-r-08-2024",name:"Command R (Aug 2024)"},{id:"command-a-03-2025",name:"Command A (Mar 2025)"}]},
{id:"comfyui",name:"ComfyUI",color:"#4CAF50",textIcon:"CF",alias:"comfyui",cat:"apikey",models:[]},
{id:"commandcode",name:"Command Code",color:"#000000",textIcon:"CC",alias:"commandcode",cat:"apikey",models:[{id:"deepseek/deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek/deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"moonshotai/Kimi-K3.1-Pro",name:"Kimi K3.1 Pro"},{id:"moonshotai/Kimi-K2.7-Code",name:"Kimi K2.7 Code"},{id:"moonshotai/Kimi-K2.7-Code-Highspeed",name:"Kimi K2.7 Code HighSpeed"},{id:"moonshotai/Kimi-K2.6",name:"Kimi K2.6"},{id:"moonshotai/Kimi-K2.5",name:"Kimi K2.5"},{id:"zai-org/GLM-5.4",name:"GLM 5.4"},{id:"zai-org/GLM-5.2",name:"GLM 5.2"},{id:"zai-org/GLM-5.2-Fast",name:"GLM 5.2 Fast"},{id:"zai-org/GLM-5.1",name:"GLM 5.1"},{id:"zai-org/GLM-5",name:"GLM 5"},{id:"MiniMaxAI/MiniMax-M3",name:"MiniMax M3"},{id:"MiniMaxAI/MiniMax-M2.7",name:"MiniMax M2.7"},{id:"MiniMaxAI/MiniMax-M2.5",name:"MiniMax M2.5"}]},
{id:"cursor",name:"Cursor IDE",color:"#00D4AA",textIcon:"CU",alias:"cu",cat:"oauth",models:[{id:"default",name:"Auto (Server Picks)"},{id:"grok-4.7",name:"Grok 4.7"},{id:"grok-4.6",name:"Grok 4.6"},{id:"grok-4.5",name:"Grok 4.5"},{id:"grok-4",name:"Grok 4"},{id:"grok-3",name:"Grok 3"},{id:"grok-composer-2.5",name:"Grok Composer 2.5"},{id:"grok-composer-2",name:"Grok Composer 2"},{id:"claude-4.5-opus-high-thinking",name:"Claude 4.5 Opus High Thinking"},{id:"claude-4.5-opus-high",name:"Claude 4.5 Opus High"},{id:"claude-4.5-sonnet-thinking",name:"Claude 4.5 Sonnet Thinking"},{id:"claude-4.5-sonnet",name:"Claude 4.5 Sonnet"},{id:"claude-4.5-haiku",name:"Claude 4.5 Haiku"},{id:"claude-4.5-opus",name:"Claude 4.5 Opus"},{id:"gpt-5.2-codex",name:"GPT 5.2 Codex"}]},
{id:"dahl",name:"Dahl Inference",color:"#1E40AF",textIcon:"DH",alias:"dahl",cat:"apikey",models:[{id:"zai-org/GLM-5.3-Flash",name:"GLM-5.3 Flash"},{id:"deepseek-ai/DeepSeek-V4-Flash-0731",name:"DeepSeek V4 Flash 0731"},{id:"MiniMaxAI/MiniMax-M2.7",name:"MiniMax M2.7"}]},
{id:"deepgram",name:"Deepgram",color:"#13EF93",textIcon:"DG",alias:"deepgram",cat:"apikey",models:[]},
{id:"deeprelay",name:"DeepRelay",color:"#4CC6F2",textIcon:"DR",alias:"deeprelay",cat:"apikey",authModes:["apikey"],models:[{id:"deepseek-v4.1-flash",name:"DeepSeek V4.1 Flash"},{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"kimi-k3.1-pro",name:"Kimi K3.1 Pro"},{id:"kimi-k3",name:"Kimi K3"},{id:"glm-5.3",name:"GLM 5.3"},{id:"glm-5.3-flash",name:"GLM 5.3 Flash"},{id:"glm-5.2",name:"GLM 5.2"},{id:"qwen3.8-max",name:"Qwen 3.8 Max"},{id:"qwen3.8-flash",name:"Qwen 3.8 Flash"},{id:"qwen3.7-max",name:"Qwen 3.7 Max"},{id:"qwen3.7-plus",name:"Qwen 3.7 Plus"},{id:"qwen3.6-plus",name:"Qwen 3.6 Plus"},{id:"qwen3.5-9b",name:"Qwen 3.5 9B"},{id:"minimax-m3.1-flash",name:"MiniMax M3.1 Flash"},{id:"muse-spark-open-816b-a42b",name:"Muse Spark Open 816B-A42B"}]},
{id:"deepseek",name:"DeepSeek",color:"#4D6BFE",textIcon:"DS",alias:"deepseek",cat:"apikey",models:[{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek-v4-pro-max",name:"DeepSeek V4 Pro Max"},{id:"deepseek-v4-pro-none",name:"DeepSeek V4 Pro No Thinking"},{id:"deepseek-v4.1-flash",name:"DeepSeek V4.1 Flash"},{id:"deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"deepseek-v4-flash-vision-exp",name:"DeepSeek V4 Flash Vision (Exp)"},{id:"deepseek-chat",name:"DeepSeek V3.2 Chat"},{id:"deepseek-reasoner",name:"DeepSeek V3.2 Reasoner"}]},
{id:"deepseek-web",name:"DeepSeek Web",color:"#4D6BFE",textIcon:"DS",alias:"deepseek-web",cat:"webCookie",models:[{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek-v4-pro-think",name:"DeepSeek V4 Pro Think"},{id:"deepseek-v4-pro-search",name:"DeepSeek V4 Pro Search"},{id:"deepseek-v4-pro-think-search",name:"DeepSeek V4 Pro Think+Search"},{id:"deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"deepseek-v4-flash-think",name:"DeepSeek V4 Flash Think"},{id:"deepseek-v4-flash-search",name:"DeepSeek V4 Flash Search"},{id:"deepseek-v4-flash-think-search",name:"DeepSeek V4 Flash Think+Search"},{id:"deepseek-chat",name:"DeepSeek Chat"},{id:"deepseek-reasoner",name:"DeepSeek Reasoner"},{id:"DeepSeek-R1",name:"DeepSeek R1"},{id:"DeepSeek-R1-Search",name:"DeepSeek R1 Search"},{id:"DeepSeek-V3.2",name:"DeepSeek V3.2"},{id:"DeepSeek-Search",name:"DeepSeek Search"}]},
{id:"desearch",name:"Desearch",color:"#1E4094",textIcon:"DS",alias:"desearch",cat:"apikey",models:[]},
{id:"edge-tts",name:"Edge TTS",color:"#0078D4",textIcon:"ET",alias:"edge-tts",cat:"freeTier",noAuth:true,models:[]},
{id:"elevenlabs",name:"ElevenLabs",color:"#6C47FF",textIcon:"EL",alias:"el",cat:"apikey",models:[]},
{id:"exa",name:"Exa",color:"#2563EB",textIcon:"EX",alias:"exa",cat:"apikey",models:[]},
{id:"fal-ai",name:"Fal.ai",color:"#2563EB",textIcon:"FL",alias:"fal-ai",cat:"apikey",models:[]},
{id:"featherless",name:"Featherless",color:"#111827",textIcon:"FL",alias:"featherless",cat:"apikey",models:[{id:"deepseek-ai/DeepSeek-V4-Pro",name:"DeepSeek V4 Pro"},{id:"deepseek-ai/DeepSeek-V4-Flash",name:"DeepSeek V4 Flash"},{id:"zai-org/GLM-5.2",name:"GLM 5.2"},{id:"zai-org/GLM-5.1",name:"GLM 5.1"},{id:"moonshotai/Kimi-K2.7-Code",name:"Kimi K2.7 Code"},{id:"moonshotai/Kimi-K2.6",name:"Kimi K2.6"},{id:"moonshotai/Kimi-K2.5",name:"Kimi K2.5"}]},
{id:"firecrawl",name:"Firecrawl",color:"#F59E0B",textIcon:"FC",alias:"firecrawl",cat:"apikey",models:[]},
{id:"fireworks",name:"Fireworks AI",color:"#7B2EF2",textIcon:"FW",alias:"fireworks",cat:"apikey",models:[{id:"accounts/fireworks/models/deepseek-v3p1",name:"DeepSeek V3.1"},{id:"accounts/fireworks/models/llama-v3p3-70b-instruct",name:"Llama 3.3 70B"},{id:"accounts/fireworks/models/qwen3-235b-a22b",name:"Qwen3 235B"}]},
{id:"fish-audio",name:"Fish Audio",color:"#1E9BF0",textIcon:"FA",alias:"fish",cat:"apikey",models:[{id:"s2.1-pro-free",name:"S2.1 Pro Free"},{id:"s2.1-pro",name:"S2.1 Pro"},{id:"s2-pro",name:"S2 Pro"},{id:"s1",name:"S1"}]},
{id:"gemini",name:"Gemini",color:"#4285F4",textIcon:"GE",alias:"gemini",cat:"freeTier",authModes:["apikey"],models:[{id:"gemini-4-hydrogen",name:"Gemini 4 Hydrogen"},{id:"gemini-4-argon",name:"Gemini 4 Argon"},{id:"gemini-3.8-flash",name:"Gemini 3.8 Flash"},{id:"gemini-3.7-flash",name:"Gemini 3.7 Flash"},{id:"gemini-3.6-flash",name:"Gemini 3.6 Flash"},{id:"gemini-3.5-flash-lite",name:"Gemini 3.5 Flash Lite"},{id:"gemini-3.1-pro-preview",name:"Gemini 3.1 Pro Preview"},{id:"gemini-3.1-flash-lite-preview",name:"Gemini 3.1 Flash Lite Preview"},{id:"gemini-3-flash-preview",name:"Gemini 3 Flash Preview"},{id:"gemini-2.5-pro",name:"Gemini 2.5 Pro"},{id:"gemini-2.5-flash",name:"Gemini 2.5 Flash"},{id:"gemini-2.5-flash-lite",name:"Gemini 2.5 Flash Lite"},{id:"gemma-4-31b-it",name:"Gemma 4 31B IT"}]},
{id:"gemini-cli",name:"Gemini CLI",color:"#4285F4",textIcon:"GE",alias:"gc",cat:"free",models:[{id:"gemini-3.1-pro-preview",name:"Gemini 3.1 Pro Preview"},{id:"gemini-3-pro-preview",name:"Gemini 3 Pro Preview"},{id:"gemini-3-flash-preview",name:"Gemini 3 Flash Preview"},{id:"gemini-3.1-flash-lite-preview",name:"Gemini 3.1 Flash Lite Preview"},{id:"gemini-2.5-pro",name:"Gemini 2.5 Pro"},{id:"gemini-2.5-flash",name:"Gemini 2.5 Flash"},{id:"gemini-2.5-flash-lite",name:"Gemini 2.5 Flash Lite"}]},
{id:"gemini-web",name:"Gemini Web",color:"#4285F4",textIcon:"GW",alias:"gemini-web",cat:"webCookie",models:[{id:"gemini-3.1-pro",name:"Gemini 3.1 Pro"},{id:"gemini-3.7-flash",name:"Gemini 3.7 Flash"},{id:"gemini-3.1-flash-lite",name:"Gemini 3.1 Flash-Lite"}]},
{id:"github",name:"GitHub Copilot",color:"#333333",textIcon:"GI",alias:"gh",cat:"oauth",models:[{id:"gpt-5-mini",name:"GPT-5 Mini"},{id:"gpt-5.3-codex",name:"GPT-5.3 Codex"},{id:"gpt-5.4",name:"GPT-5.4"},{id:"gpt-5.4-mini",name:"GPT-5.4 Mini"},{id:"gpt-5.5",name:"GPT-5.5"},{id:"gpt-5.6-luna",name:"GPT-5.6 Luna"},{id:"gpt-5.6-sol",name:"GPT-5.6 Sol"},{id:"gpt-5.6-terra",name:"GPT-5.6 Terra"},{id:"gpt-6-astra",name:"GPT-6 Astra"},{id:"gpt-6-luna",name:"GPT-6 Luna"},{id:"gpt-6-sol",name:"GPT-6 Sol"},{id:"gpt-6.1-sol",name:"GPT-6.1 Sol"},{id:"claude-fable-5",name:"Claude Fable 5"},{id:"claude-haiku-4.5",name:"Claude Haiku 4.5"},{id:"claude-haiku-5.5",name:"Claude Haiku 5.5"}]},
{id:"glm",name:"Zai GLM Coding",color:"#2563EB",textIcon:"GL",alias:"glm",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"glm-5.4",name:"GLM 5.4"},{id:"glm-5.3",name:"GLM 5.3"},{id:"glm-5.3-flash",name:"GLM 5.3 Flash (Vision)"},{id:"glm-5.2",name:"GLM 5.2"},{id:"glm-5.1",name:"GLM 5.1"},{id:"glm-5-turbo",name:"GLM 5 Turbo"},{id:"glm-5",name:"GLM 5"},{id:"glm-4.7",name:"GLM 4.7"},{id:"glm-4.6v",name:"GLM 4.6V (Vision)"}]},
{id:"glm-cn",name:"GLM (China)",color:"#DC2626",textIcon:"GC",alias:"glm-cn",cat:"apikey",models:[{id:"glm-5.4",name:"GLM 5.4"},{id:"glm-5.3",name:"GLM 5.3"},{id:"glm-5.3-flash",name:"GLM 5.3 Flash (Vision)"},{id:"glm-5.2",name:"GLM 5.2"},{id:"glm-5.1",name:"GLM 5.1"},{id:"glm-5-turbo",name:"GLM 5 Turbo"},{id:"glm-5",name:"GLM 5"},{id:"glm-4.7",name:"GLM-4.7"},{id:"glm-4.6v",name:"GLM 4.6V (Vision)"},{id:"glm-4.6",name:"GLM-4.6"},{id:"glm-4.5-air",name:"GLM-4.5-Air"}]},
{id:"google-ai-plan",name:"Google AI Ultra",color:"#4285F4",textIcon:"GO",alias:"gaip",cat:"oauth",models:[{id:"gemini-4-hydrogen",name:"Gemini 4 Hydrogen"},{id:"gemini-4-neon",name:"Gemini 4 Neon"},{id:"gemini-4-carbon",name:"Gemini 4 Carbon"},{id:"gemini-3.5-flash-lite",name:"Gemini 3.5 Flash-Lite"},{id:"gemini-flash-lite-latest",name:"Gemini Flash-Lite Latest"}]},
{id:"google-pse",name:"Google PSE",color:"#4285F4",textIcon:"GP",alias:"gpse",cat:"apikey",models:[]},
{id:"google-tts",name:"Google TTS",color:"#4285F4",textIcon:"GT",alias:"google-tts",cat:"freeTier",noAuth:true,models:[]},
{id:"grok-cli",name:"Grok CLI (Grok Build)",color:"#1DA1F2",textIcon:"GC",alias:"gcli",cat:"oauth",authModes:["oauth"],models:[{id:"grok-4.7",name:"Grok 4.7"},{id:"grok-4.5",name:"Grok 4.5"},{id:"grok-4.5-high",name:"Grok 4.5 (High)"},{id:"grok-4.5-medium",name:"Grok 4.5 (Medium)"},{id:"grok-4.5-low",name:"Grok 4.5 (Low)"}]},
{id:"grok-tts",name:"xAI (Grok)",color:"#1DA1F2",textIcon:"XA",alias:"xai",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"grok-4.7",name:"Grok 4.7"},{id:"grok-4.6",name:"Grok 4.6"},{id:"grok-4.5",name:"Grok 4.5"},{id:"grok-4",name:"Grok 4"},{id:"grok-4-fast-reasoning",name:"Grok 4 Fast Reasoning"},{id:"grok-code-fast-1",name:"Grok Code Fast"},{id:"grok-3",name:"Grok 3"}]},
{id:"grok-web",name:"Grok Web (Subscription)",color:"#1DA1F2",textIcon:"GW",alias:"grok-web",cat:"webCookie",models:[{id:"grok-3",name:"Grok 3"},{id:"grok-3-mini",name:"Grok 3 Mini (Thinking)"},{id:"grok-3-thinking",name:"Grok 3 Thinking"},{id:"grok-4",name:"Grok 4"},{id:"grok-4-mini",name:"Grok 4 Mini (Thinking)"},{id:"grok-4-thinking",name:"Grok 4 Thinking"},{id:"grok-4-heavy",name:"Grok 4 Heavy (SuperGrok)"},{id:"grok-4.1-mini",name:"Grok 4.1 Mini (Thinking)"},{id:"grok-4.1-fast",name:"Grok 4.1 Fast"},{id:"grok-4.1-expert",name:"Grok 4.1 Expert"},{id:"grok-4.1-thinking",name:"Grok 4.1 Thinking"},{id:"grok-4.2",name:"Grok 4.2 (4.20 Beta)"}]},
{id:"groq",name:"Groq",color:"#F55036",textIcon:"GQ",alias:"groq",cat:"apikey",models:[{id:"llama-3.3-70b-versatile",name:"Llama 3.3 70B"},{id:"meta-llama/llama-4-maverick-17b-128e-instruct",name:"Llama 4 Maverick"},{id:"qwen/qwen3-32b",name:"Qwen3 32B"},{id:"openai/gpt-oss-120b",name:"GPT-OSS 120B"}]},
{id:"huggingface",name:"HuggingFace",color:"#FFD21E",textIcon:"HF",alias:"huggingface",cat:"apikey",models:[]},
{id:"hyperbolic",name:"Hyperbolic",color:"#00D4FF",textIcon:"HY",alias:"hyperbolic",cat:"apikey",models:[{id:"Qwen/QwQ-32B",name:"QwQ 32B"},{id:"deepseek-ai/DeepSeek-R1",name:"DeepSeek R1"},{id:"deepseek-ai/DeepSeek-V3",name:"DeepSeek V3"},{id:"meta-llama/Llama-3.3-70B-Instruct",name:"Llama 3.3 70B"},{id:"meta-llama/Llama-3.2-3B-Instruct",name:"Llama 3.2 3B"},{id:"Qwen/Qwen2.5-72B-Instruct",name:"Qwen 2.5 72B"},{id:"Qwen/Qwen2.5-Coder-32B-Instruct",name:"Qwen 2.5 Coder 32B"},{id:"NousResearch/Hermes-3-Llama-3.1-70B",name:"Hermes 3 70B"}]},
{id:"inworld",name:"Inworld TTS",color:"#FF6B6B",textIcon:"IW",alias:"inworld",cat:"apikey",models:[{id:"inworld-tts-1.5-mini",name:"Inworld TTS 1.5 Mini ($0.01/min)"},{id:"inworld-tts-1.5-max",name:"Inworld TTS 1.5 Max ($0.025/min)"}]},
{id:"jina-ai",name:"Jina AI",color:"#2563EB",textIcon:"JA",alias:"jina",cat:"apikey",models:[{id:"jina-embeddings-v3",name:"Jina Embeddings v3"},{id:"jina-embeddings-v2-base-en",name:"Jina Embeddings v2 Base EN"},{id:"jina-embeddings-v2-base-code",name:"Jina Embeddings v2 Base Code"}]},
{id:"jina-reader",name:"Jina Reader",color:"#000000",textIcon:"JR",alias:"jina-reader",cat:"apikey",models:[]},
{id:"kilo-gateway",name:"Kilo Gateway",color:"#8B5CF6",textIcon:"KG",alias:"kgw",cat:"freeTier",authModes:["apikey"],models:[{id:"kilo-auto/free",name:"Kilo Auto Free"},{id:"nvidia/nemotron-3-super-120b-a12b:free",name:"Nemotron 3 Super 120B (Free)"},{id:"nvidia/nemotron-3-ultra-550b-a55b:free",name:"Nemotron 3 Ultra 550B (Free)"},{id:"kwaipilot/kat-coder-pro-v2.5:free",name:"Kat Coder Pro v2.5 (Free)"},{id:"kilo-auto/frontier",name:"Kilo Auto Frontier"},{id:"kilo-auto/balanced",name:"Kilo Auto Balanced"}]},
{id:"kilocode",name:"Kilo Code",color:"#FF6B35",textIcon:"KC",alias:"kc",cat:"oauth",models:[{id:"anthropic/claude-sonnet-4-20250514",name:"Claude Sonnet 4"},{id:"anthropic/claude-opus-4-20250514",name:"Claude Opus 4"},{id:"google/gemini-2.5-pro",name:"Gemini 2.5 Pro"},{id:"google/gemini-2.5-flash",name:"Gemini 2.5 Flash"},{id:"openai/gpt-4.1",name:"GPT-4.1"},{id:"openai/o3",name:"o3"},{id:"deepseek/deepseek-chat",name:"DeepSeek Chat"},{id:"deepseek/deepseek-reasoner",name:"DeepSeek Reasoner"}]},
{id:"kimchi",name:"Kimchi",color:"#FF521D",textIcon:"KC",alias:"kimchi",cat:"freeTier",authModes:["oauth","apikey"],models:[{id:"minimax-m3",name:"MiniMax-M3"},{id:"kimi-k2.7",name:"Kimi-K2.7"},{id:"kimi-k2.6",name:"Kimi-K2.6"},{id:"kimi-k2.5",name:"Kimi-K2.5"},{id:"nemotron-3-ultra-fp4",name:"Nemotron 3 Ultra FP4"},{id:"minimax-m2.7",name:"MiniMax-M2.7"},{id:"claude-opus-4-6",name:"Claude Opus 4.6"},{id:"claude-sonnet-4-6",name:"Claude Sonnet 4.6"}]},
{id:"kimi",name:"Kimi",color:"#1E3A8A",textIcon:"KM",alias:"kimi",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"kimi-k3",name:"Kimi K3"},{id:"k3",name:"Kimi K3 (Code)"},{id:"k3.1-pro",name:"Kimi K3.1 Pro (Code)"},{id:"k3.1-pro-highspeed",name:"Kimi K3.1 Pro Highspeed (Code)"},{id:"kimi-for-coding",name:"Kimi for Coding"},{id:"kimi-for-coding-highspeed",name:"Kimi for Coding Highspeed"},{id:"kimi-k2.7-code",name:"Kimi K2.7 Code"},{id:"kimi-k2.7-code-highspeed",name:"Kimi K2.7 Code Highspeed"},{id:"kimi-k2.6",name:"Kimi K2.6"},{id:"kimi-k2.5",name:"Kimi K2.5"},{id:"kimi-k2.5-thinking",name:"Kimi K2.5 Thinking"},{id:"kimi-latest",name:"Kimi Latest"}]},
{id:"kiro",name:"Kiro AI",color:"#FF6B35",textIcon:"KI",alias:"kr",cat:"free",models:[{id:"claude-opus-5.5",name:"Claude Opus 5.5"},{id:"claude-opus-5.5-thinking",name:"Claude Opus 5.5 (Thinking)"},{id:"claude-opus-5.5-agentic",name:"Claude Opus 5.5 (Agentic)"},{id:"claude-opus-5.5-thinking-agentic",name:"Claude Opus 5.5 (Thinking + Agentic)"},{id:"claude-opus-5",name:"Claude Opus 5"},{id:"claude-opus-5-thinking",name:"Claude Opus 5 (Thinking)"},{id:"claude-opus-5-agentic",name:"Claude Opus 5 (Agentic)"},{id:"claude-opus-5-thinking-agentic",name:"Claude Opus 5 (Thinking + Agentic)"},{id:"claude-opus-4.8",name:"Claude Opus 4.8"},{id:"claude-opus-4.8-thinking",name:"Claude Opus 4.8 (Thinking)"},{id:"claude-opus-4.8-agentic",name:"Claude Opus 4.8 (Agentic)"},{id:"claude-opus-4.8-thinking-agentic",name:"Claude Opus 4.8 (Thinking + Agentic)"},{id:"claude-opus-4.7",name:"Claude Opus 4.7"},{id:"claude-opus-4.7-thinking",name:"Claude Opus 4.7 (Thinking)"},{id:"claude-opus-4.7-agentic",name:"Claude Opus 4.7 (Agentic)"}]},
{id:"linkup",name:"Linkup",color:"#0EA5E9",textIcon:"LK",alias:"linkup",cat:"apikey",models:[]},
{id:"llm7",name:"LLM7",color:"#7C3AED",textIcon:"L7",alias:"llm7",cat:"apikey",authModes:["apikey"],models:[{id:"gpt-5.5",name:"GPT-5.5 (LLM7)"},{id:"claude-opus-5",name:"Claude Opus 5 (LLM7)"},{id:"deepseek-v4-flash",name:"DeepSeek V4 Flash (LLM7)"},{id:"grok-4.5",name:"Grok 4.5 (LLM7)"},{id:"kimi-k3",name:"Kimi K3 (LLM7)"}]},
{id:"local-device",name:"Local Device",color:"#64748B",textIcon:"LD",alias:"local-device",cat:"freeTier",noAuth:true,models:[]},
{id:"minimax",name:"Minimax Coding",color:"#7C3AED",textIcon:"MM",alias:"minimax",cat:"apikey",models:[{id:"MiniMax-M3.1-Flash",name:"MiniMax M3.1 Flash"},{id:"MiniMax-M3",name:"MiniMax M3"},{id:"MiniMax-M4",name:"MiniMax M4"},{id:"MiniMax-M2.7",name:"MiniMax M2.7"},{id:"MiniMax-M2.5",name:"MiniMax M2.5"},{id:"MiniMax-M2.1",name:"MiniMax M2.1"}]},
{id:"minimax-cn",name:"Minimax (China)",color:"#DC2626",textIcon:"MC",alias:"minimax-cn",cat:"apikey",models:[{id:"MiniMax-M3.1-Flash",name:"MiniMax M3.1 Flash"},{id:"MiniMax-M3",name:"MiniMax M3"},{id:"MiniMax-M4",name:"MiniMax M4"},{id:"MiniMax-M2.7",name:"MiniMax M2.7"},{id:"MiniMax-M2.5",name:"MiniMax M2.5"},{id:"MiniMax-M2.1",name:"MiniMax M2.1"}]},
{id:"minimax-code",name:"MiniMax Code",color:"#FF4D4F",textIcon:"MM",alias:"mm",cat:"oauth",authModes:["oauth"],models:[{id:"MiniMax-M3.1-Flash-Preview",name:"MiniMax M3.1 Flash Preview"},{id:"MiniMax-M3",name:"MiniMax M3"},{id:"MiniMax-M2.7",name:"MiniMax M2.7"},{id:"MiniMax-M2.7-highspeed",name:"MiniMax M2.7 Highspeed"}]},
{id:"minimax-code-global",name:"MiniMax Code (Global)",color:"#FF4D4F",textIcon:"MM",alias:"mmg",cat:"oauth",authModes:["oauth"],models:[{id:"MiniMax-M3.1-Flash-Preview",name:"MiniMax M3.1 Flash Preview"},{id:"MiniMax-M3",name:"MiniMax M3"},{id:"MiniMax-M2.7",name:"MiniMax M2.7"},{id:"MiniMax-M2.7-highspeed",name:"MiniMax M2.7 Highspeed"}]},
{id:"mistral",name:"Mistral",color:"#FF7000",textIcon:"MI",alias:"mistral",cat:"apikey",models:[{id:"mistral-large-latest",name:"Mistral Large 3"},{id:"codestral-latest",name:"Codestral"},{id:"mistral-medium-latest",name:"Mistral Medium 3"}]},
{id:"morph",name:"Morph",color:"#14B8A6",textIcon:"MP",alias:"morph",cat:"apikey",authModes:["apikey"],models:[{id:"morph-v3-large",name:"Morph v3 Large"},{id:"morph-v3-fast",name:"Morph v3 Fast"},{id:"morph-qwen35-397b",name:"Qwen 3.5 397B (Morph)"},{id:"morph-minimax27-230b",name:"MiniMax M2.7 (Morph)"},{id:"morph-qwen36-27b",name:"Qwen 3.6 27B (Morph)"},{id:"morph-dsv4flash",name:"DeepSeek V4 Flash (Morph)"}]},
{id:"muse",name:"Muse (Meta Model API)",color:"#0866FF",textIcon:"MU",alias:"muse",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"muse-spark-1.3",name:"Muse Spark 1.3"},{id:"muse-spark-1.2",name:"Muse Spark 1.2"},{id:"muse-spark-1.1",name:"Muse Spark 1.1"},{id:"muse-spark-1.3-contributor",name:"Muse Spark 1.3 Contributor"},{id:"muse-spark-1.2-contributor",name:"Muse Spark 1.2 Contributor"}]},
{id:"muse-web",name:"Muse Web",color:"#7C3AED",textIcon:"MU",alias:"muse",cat:"webCookie",models:[{id:"muse-chat",name:"Muse Chat"}]},
{id:"nace",name:"Nace Drex",color:"#1D1D16",textIcon:"DX",alias:"nace",cat:"apikey",models:[]},
{id:"nanobanana",name:"NanoBanana API",color:"#FFD700",textIcon:"🍌",alias:"nanobanana",cat:"apikey",models:[]},
{id:"nebius",name:"Nebius AI",color:"#6C5CE7",textIcon:"NB",alias:"nebius",cat:"apikey",models:[{id:"meta-llama/Llama-3.3-70B-Instruct",name:"Llama 3.3 70B Instruct"}]},
{id:"nous",name:"Nous Research",color:"#7C3AED",textIcon:"NR",alias:"nous",cat:"freeTier",authModes:["oauth","apikey"],models:[{id:"meituan/longcat-2.0:free",name:"Meituan: LongCat 2.0"},{id:"meituan/longcat-2.5-preview:free",name:"Meituan: LongCat 2.5 Preview"},{id:"stepfun/step-5-preview:free",name:"StepFun: Step 5 Preview"},{id:"upstage/solar-mini4:free",name:"Upstage: Solar Mini 4"},{id:"stepfun/step-3.7-flash:free",name:"StepFun: Step 3.7 Flash"},{id:"poolside/laguna-s-2.1:free",name:"Poolside: Laguna S 2.1"},{id:"poolside/laguna-xs-2.1:free",name:"Poolside: Laguna XS 2.1"},{id:"stealth/missingno",name:"MissingNo"}]},
{id:"nvidia",name:"NVIDIA NIM",color:"#76B900",textIcon:"NV",alias:"nvidia",cat:"freeTier",authModes:["apikey"],models:[{id:"nvidia/nemotron-3.5-lightning-30b-a3b",name:"Nemotron 3.5 Lightning"},{id:"nvidia/nemotron-3.5-bolt-e4b",name:"Nemotron 3.5 Bolt"},{id:"nvidia/nemotron-3-nano-omni-30b-a3b-reasoning",name:"Nemotron 3 Nano Omni"},{id:"nvidia/nemotron-3-ultra-550b-a55b",name:"Nemotron 3 Ultra"},{id:"poolside/laguna-xs-2.1",name:"Laguna XS 2.1"},{id:"meta/llama-guard-4-12b",name:"Llama Guard 4 12B"},{id:"nvidia/riva-translate-4b-instruct-v2",name:"Riva Translate 4B v2"},{id:"meta/llama-3.3-70b-instruct",name:"Llama 3.3 70B Instruct"},{id:"minimaxai/minimax-m2.7",name:"MiniMax M2.7"},{id:"minimaxai/minimax-m3",name:"MiniMax M3"},{id:"minimaxai/minimax-m3.1-flash",name:"MiniMax M3.1 Flash"},{id:"z-ai/glm-5.2",name:"GLM 5.2"},{id:"deepseek-ai/deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek-ai/deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"moonshotai/kimi-k2.6",name:"Kimi K2.6"}]},
{id:"ollama",name:"Ollama Cloud",color:"#ffffffff",textIcon:"OL",alias:"ollama",cat:"freeTier",authModes:["apikey"],models:[{id:"gpt-oss:120b",name:"GPT OSS 120B"},{id:"kimi-k2.5",name:"Kimi K2.5"},{id:"glm-5",name:"GLM 5"},{id:"minimax-m2.5",name:"MiniMax M2.5"},{id:"glm-4.7-flash",name:"GLM 4.7 Flash"},{id:"qwen3.5",name:"Qwen3.5"},{id:"minimax-m3",name:"MiniMax M3"},{id:"deepseek-v4.1-flash:cloud",name:"DeepSeek V4.1 Flash"}]},
{id:"ollama-local",name:"Ollama Local",color:"#ffffffff",textIcon:"OL",alias:"ollama-local",cat:"apikey",models:[]},
{id:"ollama-search",name:"Ollama Search",color:"#ffffff",textIcon:"OL",alias:"ollama-search",cat:"apikey",authModes:["apikey"],models:[]},
{id:"openai",name:"OpenAI",color:"#10A37F",textIcon:"OA",alias:"openai",cat:"apikey",models:[{id:"gpt-5.5",name:"GPT-5.5"},{id:"gpt-5.4",name:"GPT-5.4"},{id:"gpt-5.4-mini",name:"GPT-5.4 Mini"},{id:"gpt-5.4-nano",name:"GPT-5.4 Nano"},{id:"gpt-5.2",name:"GPT-5.2"},{id:"gpt-5.1",name:"GPT-5.1"},{id:"gpt-5",name:"GPT-5"},{id:"gpt-5-mini",name:"GPT-5 Mini"},{id:"gpt-5-nano",name:"GPT-5 Nano"},{id:"gpt-4o",name:"GPT-4o"},{id:"gpt-4o-mini",name:"GPT-4o Mini"},{id:"gpt-4-turbo",name:"GPT-4 Turbo"},{id:"gpt-4.1",name:"GPT-4.1"},{id:"gpt-4.1-mini",name:"GPT-4.1 Mini"},{id:"gpt-4.1-nano",name:"GPT-4.1 Nano"}]},
{id:"opencode",name:"OpenCode Free",color:"#E87040",textIcon:"OC",alias:"oc",cat:"free",noAuth:true,models:[{id:"muse-spark-1.2-contributor-free",name:"Muse Spark 1.2 Contributor Free"},{id:"muse-spark-1.3-contributor-free",name:"Muse Spark 1.3 Contributor Free"},{id:"union-alpha",name:"Union Alpha Free"}]},
{id:"opencode-go",name:"OpenCode Go",color:"#E87040",textIcon:"OC",alias:"opencode-go",cat:"apikey",authModes:["oauth","apikey"],models:[{id:"deepseek-flash",name:"DeepSeek Flash"},{id:"glm-5.3-flash",name:"GLM 5.3 Flash (Vision)"},{id:"glm-5.3",name:"GLM 5.3"},{id:"glm-5.2",name:"GLM 5.2"},{id:"glm-5.1",name:"GLM 5.1"},{id:"glm-5",name:"GLM 5"},{id:"kimi-k2.7-code",name:"Kimi K2.7 Code"},{id:"kimi-k2.6",name:"Kimi K2.6"},{id:"kimi-k2.5",name:"Kimi K2.5"},{id:"kimi-k3",name:"Kimi K3"},{id:"kimi-k3.1-pro",name:"Kimi K3.1 Pro"},{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"deepseek-v4-flash-vision-exp",name:"DeepSeek V4 Flash Vision (Exp)"},{id:"deepseek-v4.1-flash",name:"DeepSeek V4.1 Flash"}]},
{id:"opencode-zen",name:"OpenCode Zen",color:"#E87040",textIcon:"OZ",alias:"ocz",cat:"apikey",authModes:["oauth","apikey"],models:[{id:"claude-fable-5",name:"Claude Fable 5"},{id:"claude-opus-5",name:"Claude Opus 5"},{id:"claude-opus-4-8",name:"Claude Opus 4.8"},{id:"claude-opus-4-7",name:"Claude Opus 4.7"},{id:"claude-opus-4-6",name:"Claude Opus 4.6"},{id:"claude-opus-4-5",name:"Claude Opus 4.5"},{id:"claude-sonnet-5",name:"Claude Sonnet 5"},{id:"claude-sonnet-4-6",name:"Claude Sonnet 4.6"},{id:"claude-sonnet-4-5",name:"Claude Sonnet 4.5"},{id:"claude-sonnet-4",name:"Claude Sonnet 4"},{id:"claude-haiku-4-5",name:"Claude Haiku 4.5"},{id:"gemini-3.6-flash",name:"Gemini 3.6 Flash"},{id:"gemini-3.8-flash",name:"Gemini 3.8 Flash"},{id:"gemini-3.7-flash",name:"Gemini 3.7 Flash"},{id:"gemini-3.5-flash-lite",name:"Gemini 3.5 Flash Lite"}]},
{id:"opendesign-go",name:"OpenDesign Go",color:"#733CEB",textIcon:"OD",alias:"opendesign-go",cat:"apikey",authModes:["oauth","apikey"],models:[{id:"deepseek-v4.1-flash",name:"DeepSeek V4.1 Flash"},{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"deepseek-v4-flash-vision-exp",name:"DeepSeek V4 Flash Vision (Exp)"},{id:"glm-5.3-flashx",name:"GLM-5.3 Flash-X"},{id:"glm-5.3-flash",name:"GLM-5.3 Flash"},{id:"glm-5.2",name:"GLM-5.2"},{id:"kimi-k3",name:"Kimi K3"},{id:"kimi-k2.7-code",name:"Kimi K2.7 Code"},{id:"mimo-v2.6-flash",name:"MiMo V2.6 Flash"},{id:"mimo-v2.6-pro",name:"MiMo V2.6 Pro"},{id:"qwen3.7-max",name:"Qwen3.7 Max"},{id:"hy4-preview",name:"Hy4 Preview"},{id:"gpt-6.1-sol",name:"GPT 6.1 Sol"},{id:"gpt-6-sol",name:"GPT 6 Sol"}]},
{id:"openrouter",name:"OpenRouter",color:"#F97316",textIcon:"OR",alias:"openrouter",cat:"freeTier",authModes:["apikey"],models:[]},
{id:"perplexity",name:"Perplexity",color:"#20808D",textIcon:"PP",alias:"perplexity",cat:"apikey",models:[{id:"sonar-pro",name:"Sonar Pro"},{id:"sonar",name:"Sonar"}]},
{id:"perplexity-agent",name:"Perplexity Agent",color:"#20808D",textIcon:"PA",alias:"perplexity-agent",cat:"apikey",models:[{id:"perplexity/sonar",name:"Perplexity Sonar"},{id:"openai/gpt-5.5",name:"GPT-5.5"},{id:"openai/gpt-5.4",name:"GPT-5.4"},{id:"openai/gpt-5.4-mini",name:"GPT-5.4 Mini"},{id:"anthropic/claude-sonnet-4-6",name:"Claude Sonnet 4.6"},{id:"anthropic/claude-opus-4-8",name:"Claude Opus 4.8"},{id:"google/gemini-3.1-pro-preview",name:"Gemini 3.1 Pro"},{id:"xai/grok-4.20-reasoning",name:"Grok 4.20 Reasoning"},{id:"perplexity/glm-5.2",name:"GLM 5.2"},{id:"perplexity/kimi-k2.7-code",name:"Kimi K2.7 Code"},{id:"nvidia/nemotron-3-super-120b-a12b",name:"Nemotron 3 Super 120B"}]},
{id:"perplexity-web",name:"Perplexity Web (Pro/Max)",color:"#20808D",textIcon:"PW",alias:"perplexity-web",cat:"webCookie",models:[{id:"pplx-auto",name:"Perplexity Auto (Free)"},{id:"pplx-sonar",name:"Perplexity Sonar"},{id:"pplx-gpt",name:"GPT-5.4 (via Perplexity)"},{id:"pplx-gemini",name:"Gemini 3.1 Pro (via Perplexity)"},{id:"pplx-sonnet",name:"Claude Sonnet 4.6 (via Perplexity)"},{id:"pplx-opus",name:"Claude Opus 4.6 (via Perplexity)"},{id:"pplx-nemotron",name:"Nemotron 3 Super (via Perplexity)"}]},
{id:"poolside",name:"Poolside",color:"#0EA5E9",textIcon:"PS",alias:"poolside",cat:"freeTier",authModes:["apikey"],models:[{id:"poolside/laguna-s-2.1",name:"Laguna S 2.1"},{id:"poolside/laguna-xs-2.1",name:"Laguna XS 2.1"}]},
{id:"qoder",name:"Qoder",color:"#EC4899",textIcon:"QO",alias:"qd",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"ultimate",name:"Ultimate"},{id:"auto",name:"Auto"},{id:"performance",name:"Performance"},{id:"efficient",name:"Efficient"},{id:"lite",name:"Lite"},{id:"qmodel_38max",name:"Qwen3.8-Max"},{id:"qmodel_latest",name:"Qwen3.7-Max"},{id:"qmodel",name:"Qwen3.7-Plus"},{id:"qfmodel",name:"Qwen3.8-Flash"},{id:"kmodel_latest",name:"Kimi-K3"},{id:"kmodel",name:"Kimi-K2.7-Code"},{id:"gmodel",name:"GLM-5.3"},{id:"gfmodel",name:"GLM-5.3-Flash"},{id:"dmodel",name:"DeepSeek-V4-Pro"},{id:"dfmodel",name:"DeepSeek-V4-Flash"}]},
{id:"qoder-cn",name:"Qoder CN",color:"#EC4899",textIcon:"QO",alias:"qdcn",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"ultimate",name:"Ultimate"},{id:"auto",name:"Auto"},{id:"performance",name:"Performance"},{id:"efficient",name:"Efficient"},{id:"lite",name:"Lite"},{id:"qmodel_38max",name:"Qwen3.8-Max"},{id:"qmodel_latest",name:"Qwen3.7-Max"},{id:"qmodel",name:"Qwen3.7-Plus"},{id:"qfmodel",name:"Qwen3.8-Flash"},{id:"kmodel_latest",name:"Kimi-K3"},{id:"kmodel",name:"Kimi-K2.7-Code"},{id:"gmodel",name:"GLM-5.3"},{id:"gfmodel",name:"GLM-5.3-Flash"},{id:"dmodel",name:"DeepSeek-V4-Pro"},{id:"dfmodel",name:"DeepSeek-V4-Flash"}]},
{id:"qwencloud",name:"QwenCloud",color:"#8B3DFE",textIcon:"QC",alias:"qwencloud",cat:"apikey",authModes:["apikey"],models:[{id:"auto",name:"Auto"},{id:"qwen4-max",name:"Qwen4 Max"},{id:"qwen4-max-preview",name:"Qwen4 Max Preview"},{id:"qwen3.8-max",name:"Qwen3.8 Max"},{id:"qwen3.8-flash",name:"Qwen3.8 Flash"},{id:"qwen3.7-max",name:"Qwen3.7 Max"},{id:"qwen3.7-plus",name:"Qwen3.7 Plus"},{id:"qwen3.6-flash",name:"Qwen3.6 Flash"},{id:"glm-5.3",name:"GLM 5.3"},{id:"glm-5.2",name:"GLM 5.2"},{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"deepseek-v4-pro-0813",name:"DeepSeek V4 Pro 0813"},{id:"deepseek-v4-flash-0731",name:"DeepSeek V4 Flash 0731"},{id:"deepseek-v4.1-flash",name:"DeepSeek V4.1 Flash"},{id:"deepseek-v4.1-flash-1017",name:"DeepSeek V4.1 Flash 1017"}]},
{id:"recraft",name:"Recraft",color:"#EC4899",textIcon:"RC",alias:"recraft",cat:"apikey",models:[]},
{id:"runcrate",name:"Runcrate",color:"#1A2B79",textIcon:"RC",alias:"runcrate",cat:"apikey",models:[{id:"deepseek-ai/DeepSeek-V4.1-Flash",name:"DeepSeek V4.1 Flash"},{id:"deepseek-ai/DeepSeek-V4.1-Flash-1017",name:"DeepSeek V4.1 Flash 1017"},{id:"zai-org/GLM-5.3",name:"GLM 5.3"},{id:"zai-org/GLM-5.3-Flash",name:"GLM 5.3 Flash"},{id:"Qwen/Qwen3.8-Flash",name:"Qwen3.8 Flash"},{id:"openai/gpt-oss-120b",name:"gpt-oss 120B"}]},
{id:"runwayml",name:"Runway ML",color:"#000000",textIcon:"RW",alias:"runwayml",cat:"apikey",models:[]},
{id:"sdwebui",name:"SD WebUI",color:"#FF7043",textIcon:"SD",alias:"sdwebui",cat:"apikey",models:[]},
{id:"searchapi",name:"SearchAPI",color:"#0EA5A4",textIcon:"SA",alias:"searchapi",cat:"apikey",models:[]},
{id:"searxng",name:"SearXNG",color:"#3B82F6",textIcon:"SX",alias:"searxng",cat:"freeTier",noAuth:true,models:[]},
{id:"selfhosted-embedding",name:"Self-hosted Embedding",color:"#ffffffff",textIcon:"SE",alias:"selfhosted-embedding",cat:"apikey",models:[]},
{id:"selfhosted-stt",name:"Self-hosted STT",color:"#ffffffff",textIcon:"ST",alias:"selfhosted-stt",cat:"apikey",models:[]},
{id:"selfhosted-tts",name:"Self-hosted TTS",color:"#ffffffff",textIcon:"TT",alias:"selfhosted-tts",cat:"apikey",models:[]},
{id:"sensenova",name:"SenseNova",color:"#5B5CE2",textIcon:"SN",alias:"sensenova",cat:"apikey",models:[{id:"sensenova-6.8-flash",name:"SenseNova 6.8 Flash"},{id:"sensenova-6.8-flash-lite",name:"SenseNova 6.8 Flash Lite"},{id:"deepseek-flash",name:"DeepSeek V4.1 Flash"},{id:"deepseek-v4-flash",name:"DeepSeek V4 Flash"},{id:"glm-5.3",name:"GLM-5.3"},{id:"glm-5.2",name:"GLM-5.2"},{id:"kimi-k3",name:"Kimi K3"}]},
{id:"sensenova-intl",name:"SenseNova (Intl)",color:"#5B5CE2",textIcon:"SN",alias:"sensenova-intl",cat:"apikey",models:[{id:"sensenova-6.8-flash",name:"SenseNova 6.8 Flash"},{id:"sensenova-6.8-flash-lite",name:"SenseNova 6.8 Flash Lite"},{id:"sensenova-6.7-flash-lite",name:"SenseNova 6.7 Flash Lite"}]},
{id:"serper",name:"Serper",color:"#4F46E5",textIcon:"SP",alias:"serper",cat:"apikey",models:[]},
{id:"siliconflow",name:"SiliconFlow",color:"#5B6EF5",textIcon:"SF",alias:"siliconflow",cat:"apikey",models:[{id:"deepseek-ai/DeepSeek-V4-Pro",name:"DeepSeek V4 Pro"},{id:"deepseek-ai/DeepSeek-V4-Flash",name:"DeepSeek V4 Flash"},{id:"deepseek-ai/DeepSeek-V3.2",name:"DeepSeek V3.2"},{id:"deepseek-ai/DeepSeek-V3.2-Exp",name:"DeepSeek V3.2 Exp"},{id:"deepseek-ai/DeepSeek-V3.1",name:"DeepSeek V3.1"},{id:"deepseek-ai/DeepSeek-V3.1-Terminus",name:"DeepSeek V3.1 Terminus"},{id:"deepseek-ai/DeepSeek-R1",name:"DeepSeek R1"},{id:"Qwen/Qwen3.5-397B-A17B",name:"Qwen 3.5 397B A17B"},{id:"Qwen/Qwen3.5-122B-A10B",name:"Qwen 3.5 122B A10B"},{id:"zai-org/GLM-5.1",name:"GLM 5.1"},{id:"zai-org/GLM-5",name:"GLM 5"},{id:"moonshotai/Kimi-K2.6",name:"Kimi K2.6"},{id:"moonshotai/Kimi-K2.5",name:"Kimi K2.5"},{id:"openai/gpt-oss-120b",name:"GPT OSS 120B"},{id:"MiniMaxAI/MiniMax-M2.5",name:"MiniMax M2.5"}]},
{id:"stability-ai",name:"Stability AI",color:"#8B5CF6",textIcon:"SA",alias:"stability-ai",cat:"apikey",models:[]},
{id:"synthetic",name:"Synthetic",color:"#111827",textIcon:"SY",alias:"synthetic",cat:"apikey",authModes:["apikey"],models:[{id:"hf:zai-org/GLM-5.3",name:"GLM 5.3"},{id:"hf:zai-org/GLM-5.3-Flash",name:"GLM 5.3 Flash"},{id:"hf:zai-org/GLM-4.7-Flash",name:"GLM 4.7 Flash"},{id:"hf:moonshotai/Kimi-K3",name:"Kimi K3"},{id:"hf:deepseek-ai/DeepSeek-V4.1-Flash",name:"DeepSeek V4.1 Flash"},{id:"hf:deepseek-ai/DeepSeek-V4.1-Flash-1017",name:"DeepSeek V4.1 Flash 1017"},{id:"hf:Qwen/Qwen3.8-27B",name:"Qwen3.8 27B"},{id:"hf:openai/gpt-oss-120b",name:"GPT-OSS 120B"},{id:"hf:nvidia/NVIDIA-Nemotron-3-Super-120B-A12B-NVFP4",name:"Nemotron 3 Super 120B"}]},
{id:"tavily",name:"Tavily",color:"#5B21B6",textIcon:"TV",alias:"tavily",cat:"apikey",models:[]},
{id:"tencent",name:"Tencent Hunyuan",color:"#0052D9",textIcon:"HY",alias:"hunyuan",cat:"apikey",authModes:["apikey"],models:[{id:"hunyuan-turbos-latest",name:"Hunyuan TurboS Latest"},{id:"hunyuan-t1-latest",name:"Hunyuan T1 Latest"}]},
{id:"tinyfish",name:"TinyFish",color:"#FF6700",textIcon:"TF",alias:"tinyfish",cat:"apikey",models:[]},
{id:"together",name:"Together AI",color:"#0F6FFF",textIcon:"TG",alias:"together",cat:"apikey",models:[{id:"meta-llama/Llama-3.3-70B-Instruct-Turbo",name:"Llama 3.3 70B Turbo"},{id:"deepseek-ai/DeepSeek-R1",name:"DeepSeek R1"},{id:"Qwen/Qwen3-235B-A22B",name:"Qwen3 235B"},{id:"meta-llama/Llama-4-Maverick-17B-128E-Instruct-FP8",name:"Llama 4 Maverick"}]},
{id:"tokenharbor",name:"Token Harbor",color:"#0F766E",textIcon:"TH",alias:"tokenharbor",cat:"apikey",models:[{id:"claude-opus-5.5",name:"Claude Opus 5.5"},{id:"claude-sonnet-5",name:"Claude Sonnet 5"},{id:"gpt-6-astra",name:"GPT-6 Astra"},{id:"gpt-6-sol",name:"GPT-6 Sol"},{id:"deepseek-v4.1-flash:free",name:"DeepSeek V4.1 Flash (Free)"},{id:"grok-4.7",name:"Grok 4.7"}]},
{id:"tokenrouter",name:"TokenRouter",color:"#0EA5E9",textIcon:"TR",alias:"tokenrouter",cat:"apikey",models:[{id:"anthropic/claude-haiku-4.5",name:"Claude Haiku 4.5"},{id:"anthropic/claude-sonnet-4.6",name:"Claude Sonnet 4.6"},{id:"anthropic/claude-opus-4.8",name:"Claude Opus 4.8"},{id:"anthropic/claude-opus-4.8-fast",name:"Claude Opus 4.8 Fast"},{id:"openai/gpt-5.4",name:"Gpt 5.4"},{id:"openai/gpt-5.4-mini",name:"Gpt 5.4 Mini"},{id:"openai/gpt-5.4-pro",name:"Gpt 5.4 Pro"},{id:"openai/gpt-5.5",name:"Gpt 5.5"},{id:"openai/gpt-5.6-sol",name:"Gpt 5.6 Sol"},{id:"google/gemini-3.5-flash",name:"Gemini 3.5 Flash"},{id:"google/gemini-3.6-flash",name:"Gemini 3.6 Flash"},{id:"deepseek/deepseek-v4-flash",name:"Deepseek V4 Flash"},{id:"deepseek/deepseek-v4-pro",name:"Deepseek V4 Pro"},{id:"qwen/qwen3-coder-next",name:"Qwen3 Coder Next"},{id:"qwen/qwen3.7-max",name:"Qwen3.7 Max"}]},
{id:"topaz",name:"Topaz",color:"#059669",textIcon:"TP",alias:"topaz",cat:"apikey",models:[]},
{id:"trae",name:"Trae",color:"#FF6A00",textIcon:"TR",alias:"tr",cat:"oauth",authModes:["oauth"],models:[{id:"auto",name:"Auto (Server Picks)"},{id:"work",name:"Work (Fast)"},{id:"gemini-3.1-pro",name:"Gemini 3.1 Pro"},{id:"gemini-3-flash-solo",name:"Gemini 3 Flash"},{id:"minimax-m3",name:"MiniMax M3"},{id:"minimax-m2.7",name:"MiniMax M2.7"},{id:"kimi-k2.5",name:"Kimi K2.5"},{id:"gpt-5.4",name:"GPT 5.4"},{id:"gpt-5.2",name:"GPT 5.2"}]},
{id:"uc-web",name:"UC Web",color:"#F43F5E",textIcon:"UC",alias:"uc",cat:"webCookie",models:[]},
{id:"v1m",name:"v1m (System One)",color:"#6366F1",textIcon:"V1",alias:"v1m",cat:"apikey",models:[]},
{id:"venice",name:"Venice AI",color:"#DC2626",textIcon:"VE",alias:"venice",cat:"apikey",models:[{id:"venice-uncensored-1-2",name:"Venice Uncensored 1.2"},{id:"zai-org-glm-5",name:"GLM-5"},{id:"qwen3-235b-a22b-instruct-2507",name:"Qwen3 235B A22B Instruct"},{id:"qwen3-coder-480b-a35b-instruct-turbo",name:"Qwen3 Coder 480B A35B Turbo"},{id:"qwen3-vl-235b-a22b",name:"Qwen3 VL 235B A22B"},{id:"deepseek-v4-pro",name:"DeepSeek V4 Pro"},{id:"llama-3.3-70b",name:"Llama 3.3 70B"},{id:"hermes-3-llama-3.1-405b",name:"Hermes 3 Llama 3.1 405B"},{id:"mistral-small-3-2-24b-instruct",name:"Mistral Small 3.2 24B"}]},
{id:"veoaifree-web",name:"Veo AI Free Web",color:"#EA4335",textIcon:"VF",alias:"veo-free",cat:"apikey",models:[]},
{id:"vercel-ai-gateway",name:"Vercel AI Gateway",color:"#111827",textIcon:"VG",alias:"vercel-ai-gateway",cat:"apikey",models:[]},
{id:"vertex",name:"Vertex AI",color:"#4285F4",textIcon:"VX",alias:"vertex",cat:"freeTier",models:[{id:"gemini-4-argon",name:"Gemini 4 Argon"},{id:"gemini-3.1-pro-preview",name:"Gemini 3.1 Pro Preview"},{id:"gemini-3.1-flash-lite-preview",name:"Gemini 3.1 Flash Lite Preview"},{id:"gemini-3-flash-preview",name:"Gemini 3 Flash Preview"},{id:"gemini-2.5-flash",name:"Gemini 2.5 Flash"}]},
{id:"vertex-partner",name:"Vertex Partner",color:"#34A853",textIcon:"VP",alias:"vertex-partner",cat:"apikey",models:[{id:"deepseek-ai/deepseek-v3.2-maas",name:"DeepSeek V3.2 (Vertex)"},{id:"qwen/qwen3-next-80b-a3b-thinking-maas",name:"Qwen3 Next 80B Thinking (Vertex)"},{id:"qwen/qwen3-next-80b-a3b-instruct-maas",name:"Qwen3 Next 80B Instruct (Vertex)"},{id:"zai-org/glm-5-maas",name:"GLM-5 (Vertex)"}]},
{id:"volcengine-ark",name:"Volcengine Ark",color:"#1677FF",textIcon:"ARK",alias:"volcengine-ark",cat:"apikey",models:[{id:"Doubao-Seed-2.0-Code",name:"Doubao-Seed-2.0-Code"},{id:"Doubao-Seed-2.0-pro",name:"Doubao-Seed-2.0-pro"},{id:"Doubao-Seed-2.0-lite",name:"Doubao-Seed-2.0-lite"},{id:"Doubao-Seed-Code",name:"Doubao-Seed-Code"},{id:"DeepSeek-V4-Flash",name:"DeepSeek-V4-Flash"},{id:"DeepSeek-V4-Pro",name:"DeepSeek-V4-Pro"},{id:"GLM-5.1",name:"GLM-5.1"},{id:"MiniMax-M2.7",name:"MiniMax-M2.7"},{id:"Kimi-K2.6",name:"Kimi-K2.6"}]},
{id:"voyage-ai",name:"Voyage AI",color:"#0EA5E9",textIcon:"VG",alias:"voyage-ai",cat:"apikey",models:[]},
{id:"windsurf",name:"Windsurf",color:"#14B8A6",textIcon:"WI",alias:"ws",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"swe-1.6-fast",name:"SWE-1.6 Fast"},{id:"swe-1.6",name:"SWE-1.6"},{id:"swe-1.5-fast",name:"SWE-1.5 Fast"},{id:"swe-1.5",name:"SWE-1.5"},{id:"claude-opus-4.7-max",name:"Claude Opus 4.7 Max"},{id:"claude-opus-4.7-xhigh",name:"Claude Opus 4.7 XHigh"},{id:"claude-opus-4.7-high",name:"Claude Opus 4.7 High"},{id:"claude-opus-4.7-medium",name:"Claude Opus 4.7 Medium"},{id:"claude-opus-4.7-low",name:"Claude Opus 4.7 Low"},{id:"claude-opus-4.7-review",name:"Claude Opus 4.7 Review"},{id:"claude-sonnet-4.6-thinking-1m",name:"Claude Sonnet 4.6 Thinking 1M"},{id:"claude-sonnet-4.6-1m",name:"Claude Sonnet 4.6 1M"},{id:"claude-sonnet-4.6-thinking",name:"Claude Sonnet 4.6 Thinking"},{id:"claude-sonnet-4.6",name:"Claude Sonnet 4.6"},{id:"claude-opus-4.6-thinking",name:"Claude Opus 4.6 Thinking"}]},
{id:"xiaomi-mimo",name:"Xiaomi MiMo",color:"#FF6900",textIcon:"XM",alias:"xiaomi-mimo",cat:"oauth",authModes:["oauth","apikey"],models:[{id:"mimo-v2.6-pro",name:"MiMo V2.6 Pro"},{id:"mimo-v2.6-flash",name:"MiMo V2.6 Flash"},{id:"mimo-v2.6-pro-ultraspeed",name:"MiMo V2.6 Pro UltraSpeed"},{id:"mimo-v2.5-pro",name:"MiMo V2.5 Pro"},{id:"mimo-v2.5",name:"MiMo V2.5"},{id:"mimo-v2-omni",name:"MiMo V2 Omni"},{id:"mimo-v2-flash",name:"MiMo V2 Flash"}]},
{id:"xiaomi-tokenplan",name:"Xiaomi MiMo (Token Plan)",color:"#FF6700",textIcon:"XT",alias:"xiaomi-tokenplan",cat:"apikey",models:[{id:"mimo-v2.6-pro",name:"MiMo V2.6 Pro"},{id:"mimo-v2.6-flash",name:"MiMo V2.6 Flash"}]},
{id:"xquik",name:"Xquik",color:"#5C3327",textIcon:"XQ",alias:"xquik",cat:"apikey",models:[]},
{id:"youcom",name:"You.com Search",color:"#7C3AED",textIcon:"YC",alias:"youcom",cat:"apikey",models:[]},
{id:"zed",name:"Zed",color:"#A855F7",textIcon:"ZE",alias:"zd",cat:"oauth",models:[]}
];
const previewById = Object.fromEntries(previewProviders.map((p) => [p.id, p]));

const RECONNECT_UNSUPPORTED_PROVIDERS = new Set(["kiro", "cursor", "zed", "gitlab", "codex", "xai", "trae", "windsurf", "xiaomi-mimo"]);
const MCODE_LEASE_PROVIDERS = new Set(["minimax-code", "minimax-code-global"]);
const WEB_LOGIN_PROVIDERS = new Set(["grok-web", "chatgpt-web", "gemini-web", "muse-web", "deepseek-web", "uc-web"]);
const LIVE_MODEL_CATALOG_PROVIDERS = new Set(["cursor", "zed", "claude", "commandcode", "antigravity"]);
const AUTO_PING_SETTINGS_KEYS = { claude: "claudeAutoPing", codex: "codexAutoPing" };

const route = useRoute();
const router = useRouter();
const { copied, copy } = useCopyToClipboard();

const providerId = computed(() => route.params.id || "");
const isOpenAICompatible = computed(() => providerId.value.startsWith("openai-compatible-"));
const isAnthropicCompatible = computed(() => providerId.value.startsWith("anthropic-compatible-"));
const isCompatible = computed(() => isOpenAICompatible.value || isAnthropicCompatible.value);

const providerNodes = ref([]);
const providerNodesLoading = ref(false);
const providerNodesError = ref("");
const providerNode = computed(() => providerNodes.value.find((n) => n && n.id === providerId.value) || null);
const providerNotFound = computed(() => {
  if (!isCompatible.value) return !previewById[providerId.value];
  return !providerNodesLoading.value && !providerNodesError.value && !providerNode.value;
});
async function fetchProviderNodesDetail() {
  if (!isCompatible.value) return;
  providerNodesLoading.value = true;
  providerNodesError.value = "";
  try {
    const res = await fetch("/api/provider-nodes", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    const items = data && Array.isArray(data.nodes) ? data.nodes : null;
    if (!items) throw new Error("Invalid provider nodes response");
    providerNodes.value = items
      .filter((n) => n && String(n.id || "").trim())
      .map((n) => ({ id: String(n.id), name: String(n.name || n.id), type: n.type, apiType: n.apiType, prefix: n.prefix, baseUrl: n.baseUrl }));
  } catch (error) {
    providerNodes.value = [];
    providerNodesError.value = error?.message || "Failed to load provider";
  } finally {
    providerNodesLoading.value = false;
  }
}

const providerInfo = computed(() => {
  const node = providerNode.value;
  if (node) {
    return {
      id: node.id,
      name: node.name || (node.type === "anthropic-compatible" ? "Anthropic Compatible" : "OpenAI Compatible"),
      color: node.type === "anthropic-compatible" ? "#D97757" : "#10A37F",
      textIcon: node.type === "anthropic-compatible" ? "AC" : "OC",
      apiType: node.apiType,
      baseUrl: node.baseUrl,
      type: node.type,
    };
  }
  const p = previewById[providerId.value];
  if (!p) return null;
  return { id: p.id, name: p.name, color: p.color, textIcon: p.textIcon, authModes: p.authModes || [], noAuth: !!p.noAuth, category: p.cat };
});

const authModes = computed(() => providerInfo.value?.authModes || []);
const isOAuth = computed(() => {
  const p = previewById[providerId.value];
  return !!p && (p.cat === "oauth" || p.cat === "free" || authModes.value.includes("oauth"));
});
const supportsApiKeyAuth = computed(() => {
  const p = previewById[providerId.value];
  return !!p && (p.cat === "apikey" || p.cat === "freeTier" || authModes.value.includes("apikey"));
});
const supportsReconnect = computed(() => isOAuth.value && !RECONNECT_UNSUPPORTED_PROVIDERS.has(providerId.value));
const isFreeNoAuth = computed(() => !!providerInfo.value?.noAuth);
const hasDualAuthModes = computed(() => !isCompatible.value && isOAuth.value && supportsApiKeyAuth.value);

const oauthConnectionLabel = computed(() => {
  const id = providerId.value;
  if (id === "xai") return "Grok Build OAuth";
  if (id === "grok-cli") return "Grok CLI Device Login";
  if (id === "kimi") return "Kimi Coding OAuth";
  if (id === "opencode-go" || id === "opencode-zen") return "OpenCode Console Sign-in";
  if (id === "opendesign-go") return "OpenDesign Sign-in";
  return "OAuth";
});
const apiKeyConnectionLabel = computed(() => {
  const id = providerId.value;
  if (id === "xai") return "xAI API Key";
  if (id === "kimi") return "Kimi API Key";
  if (id === "qoder" || id === "qoder-cn") return "PAT";
  return "API Key";
});

const providerAlias = computed(() => previewById[providerId.value]?.alias || providerId.value);
const providerStorageAlias = computed(() => (isCompatible.value ? providerId.value : providerAlias.value));
const providerDisplayAlias = computed(() => (isCompatible.value ? providerNode.value?.prefix || providerId.value : providerAlias.value));

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const staticModels = computed(() => previewById[providerId.value]?.models || []);
const models = computed(() => staticModels.value);
const modelAliases = ref({});
const customModels = ref([]);
const kiloFreeModels = ref([]);
const suggestedModels = ref([]);
const liveModelsError = ref(null);

const allModels = computed(() =>
  [...models.value, ...kiloFreeModels.value.filter((fm) => !models.value.some((m) => m.id === fm.id))].filter(
    (m) => !m.kinds || m.kinds.includes("llm"),
  ),
);
const disabledModelIds = ref([]);
const disabledSet = computed(() => new Set(disabledModelIds.value));
const displayModels = computed(() => allModels.value.filter((m) => !disabledSet.value.has(m.id)));
const disabledDisplayModels = computed(() => allModels.value.filter((m) => disabledSet.value.has(m.id)));

// ponytail: getProviderCustomModelRows asal dari shared util; derivasi lokal kecil setara.
const customModelRows = computed(() => {
  const rows = [];
  for (const m of customModels.value) {
    if (m.providerAlias !== providerStorageAlias.value) continue;
    if ((m.kind || m.type || "llm") !== "llm") continue;
    rows.push({ id: m.id, name: m.name, alias: undefined, source: "custom", fullModel: `${providerDisplayAlias.value}/${m.id}` });
  }
  for (const [alias, full] of Object.entries(modelAliases.value)) {
    if (!String(full).startsWith(`${providerStorageAlias.value}/`)) continue;
    const id = String(full).slice(providerStorageAlias.value.length + 1);
    if (rows.some((r) => r.id === id)) continue;
    rows.push({ id, alias, source: "alias", fullModel: `${providerDisplayAlias.value}/${id}` });
  }
  return rows;
});

// ponytail: getCaps/useModelCaps asal dari shared hook; preview lokal — vision/reasoning berdasarkan pola nama model asal sederhana.
const CAPACITY_META_LOCAL = {
  vision: { icon: "visibility", label: "Vision", desc: "Supports image input", color: "text-blue-500" },
  reasoning: { icon: "neurology", label: "Reasoning", desc: "Supports reasoning / thinking", color: "text-amber-500" },
};
function capsForModel(modelId) {
  const id = String(modelId || "").toLowerCase();
  const vision = /(vision|gpt-4o|gpt-5|gemini|claude|qwen.*vl|llava)/.test(id);
  const reasoning = /(reason|thinking|o1|o3|o4|r1|deepseek|claude|gpt-5|gemini-2\.5|kimi|glm|qwen3)/.test(id);
  return { vision, reasoning };
}
// ponytail: thinkingLevels asal dari open-sse registry; preview lokal berdasarkan pola model umum (claude/gpt/gemini/deepseek/kimi).
function previewThinkingLevels(modelId) {
  const id = String(modelId || "").toLowerCase();
  if (/gpt-5|codex/.test(id)) return ["minimal", "low", "medium", "high", "xhigh"];
  if (/gemini-3/.test(id)) return ["minimal", "low", "medium", "high"];
  if (/gemini/.test(id)) return ["low", "medium", "high"];
  if (/deepseek/.test(id)) return ["high", "max"];
  if (/kimi/.test(id)) return ["low", "medium", "high", "max"];
  if (/claude/.test(id)) return ["low", "medium", "high", "max"];
  if (/glm|zai/.test(id)) return ["thinking"];
  return null;
}
const thinkingMode = ref("auto");
const providerThinkingLevels = computed(() => {
  const set = new Set();
  const seen = new Set();
  const add = (modelId) => {
    if (!modelId || seen.has(modelId)) return;
    seen.add(modelId);
    const lv = previewThinkingLevels(modelId);
    if (lv) lv.forEach((l) => set.add(l));
  };
  allModels.value.forEach((m) => add(m.id));
  customModels.value.forEach((m) => { if (m.providerAlias === providerStorageAlias.value) add(m.id); });
  return set.size ? ["auto", ...[...set]] : null;
});
function resolveThinkingSuffix(modelId) {
  if (!thinkingMode.value || thinkingMode.value === "auto") return null;
  const levels = previewThinkingLevels(modelId);
  return levels && levels.includes(thinkingMode.value) ? thinkingMode.value : null;
}

const proxyPools = ref([]);
async function fetchDetailProxyPools() {
  try {
    const res = await fetch("/api/proxy-pools", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok || !data || !Array.isArray(data.proxyPools)) return;
    proxyPools.value = data.proxyPools;
  } catch {
    proxyPools.value = [];
  }
}
const connections = ref([]);
const connFetchSeq = ref(0);
const disabledFetchSeq = ref(0);
function isEmptyVal(v) {
  return v === null || v === undefined || (typeof v === "string" && !v.trim()) || (Array.isArray(v) && v.length === 0) || (typeof v === "object" && !Array.isArray(v) && Object.keys(v).length === 0);
}
function connFromApiDetail(v, idx) {
  const id = String(v.id || "").trim();
  if (!id) return null;
  let name = String(v.name || "").trim();
  if (!name) name = String(v.email || "").trim();
  const ts = String(v.testStatus || "").toLowerCase();
  const status = !isEmptyVal(v.lastError) || !isEmptyVal(v.errorCode) || ["error", "expired", "unavailable"].includes(ts) ? "error" : "active";
  return {
    ...v,
    id,
    name,
    authType: String(v.authType || "").trim().toLowerCase(),
    isActive: v.isActive === undefined || v.isActive === null ? true : v.isActive,
    testStatus: status,
    priority: typeof v.priority === "number" ? v.priority : idx + 1,
    providerSpecificData: v.providerSpecificData && typeof v.providerSpecificData === "object" ? v.providerSpecificData : {},
  };
}
async function fetchDetailConnections() {
  const seq = ++connFetchSeq.value;
  const id = providerId.value;
  if (!id || isFreeNoAuth.value) return;
  try {
    const filter = JSON.stringify({ provider: id });
    const res = await fetch(`/api/connections?filter=${encodeURIComponent(filter)}`, { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (!Array.isArray(data) || seq !== connFetchSeq.value) return;
    connections.value = data.map(connFromApiDetail).filter(Boolean);
  } catch {
    // ponytail: gagal fetch pertahankan preview lokal (pola Leptos).
  }
}
async function fetchDisabledModels() {
  const seq = ++disabledFetchSeq.value;
  const alias = providerStorageAlias.value;
  if (isCompatible.value || !alias) return;
  try {
    const res = await fetch(`/api/models/disabled?providerAlias=${encodeURIComponent(alias)}`, { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (!data || !Array.isArray(data.ids) || seq !== disabledFetchSeq.value) return;
    disabledModelIds.value = data.ids.filter((x) => typeof x === "string");
  } catch {
    // ponytail: gagal fetch pertahankan state lokal.
  }
}
watch(
  providerId,
  (id) => {
    connections.value = [];
    selectedConnectionIds.value = [];
    disabledModelIds.value = [];
    modelTestResults.value = {};
    oneByOneResults.value = {};
    oneByOneSummary.value = null;
    fetchProviderNodesDetail();
    fetchDetailProxyPools();
    fetchDetailConnections();
    fetchDisabledModels();
  },
  { immediate: true },
);

const showOAuthModal = ref(false);
const reconnectConnectionId = ref(null);
const showXiaomiMimoModal = ref(false);
const showIFlowCookieModal = ref(false);
const showAddApiKeyModal = ref(false);
const addConnectionError = ref("");
const showBulkImportCodex = ref(false);
const showBulkImportGrokCli = ref(false);
const showEditModal = ref(false);
const showEditNodeModal = ref(false);
const showBulkProxyModal = ref(false);
const selectedConnection = ref(null);
const modelTestResults = ref({});
const modelsTestError = ref("");
const testingModelIds = ref(new Set());
const showAddCustomModel = ref(false);
const selectedConnectionIds = ref([]);
const bulkProxyPoolId = ref("__none__");
const bulkUpdatingProxy = ref(false);
const providerStrategy = ref(null);
const providerStickyLimit = ref("1");
const autoPing = ref({ enabled: false, connections: {}, schedules: {} });
const scheduleConnection = ref(null);
const confirmState = ref(null);
const showAgRiskModal = ref(false);
const oneByOneRunning = ref(false);
const oneByOneStopping = ref(false);
const oneByOneCurrentConnectionId = ref(null);
const oneByOneResults = ref({});
const oneByOneSummary = ref(null);
const importingQoderModels = ref(false);
const importingClineModels = ref(false);
const headerImgError = ref(false);

const selectedConnections = computed(() => connections.value.filter((c) => selectedConnectionIds.value.includes(c.id)));
const allSelected = computed(() => connections.value.length > 0 && selectedConnectionIds.value.length === connections.value.length);
const activePools = computed(() => proxyPools.value.filter((p) => p.isActive === true));
const selectedProxySummary = computed(() => {
  if (selectedConnections.value.length === 0) return "";
  const poolIds = new Set(selectedConnections.value.map((c) => c.providerSpecificData?.proxyPoolId || "__none__"));
  if (poolIds.size === 1) {
    const onlyId = [...poolIds][0];
    if (onlyId === "__none__") return "All selected currently unbound";
    const pool = proxyPools.value.find((p) => p.id === onlyId);
    return `All selected currently bound to ${pool?.name || onlyId}`;
  }
  return "Selected connections have mixed proxy bindings";
});
const headerIconPath = computed(() => {
  const info = providerInfo.value;
  if (!info) return "";
  if (isOpenAICompatible.value && info.apiType) return info.apiType === "responses" ? "/providers/oai-r.png" : "/providers/oai-cc.png";
  if (isAnthropicCompatible.value) return "/providers/anthropic-m.png";
  return `/providers/${info.id}.png`;
});
const isLiveCatalog = computed(() => LIVE_MODEL_CATALOG_PROVIDERS.has(providerId.value));

function getScheduleSlotLabelsLocal(schedule) {
  if (!schedule?.enabled) return [];
  const parts = String(schedule.anchor || "09:30").split(":").map(Number);
  const hour = parts[0] || 9;
  const minute = parts[1] || 30;
  const windowHours = Number(schedule.windowHours) || 5;
  const slotsPerDay = Number(schedule.slotsPerDay) || 3;
  const labels = [];
  let total = hour * 60 + minute;
  for (let i = 0; i < slotsPerDay; i++) {
    labels.push(`${String(Math.floor(total / 60) % 24).padStart(2, "0")}:${String(total % 60).padStart(2, "0")}`);
    total += Math.round(windowHours * 60);
  }
  return labels;
}
function autoPingFor(conn) {
  if (!AUTO_PING_SETTINGS_KEYS[providerId.value] || conn.authType !== "oauth") return null;
  const reactiveOn = autoPing.value.connections[conn.id] === true;
  const scheduleOn = autoPing.value.schedules?.[conn.id]?.enabled === true;
  return {
    isActive: reactiveOn || scheduleOn,
    reactiveOn,
    provider: providerId.value,
    scheduleOn,
    scheduleSummary: getScheduleSlotLabelsLocal(autoPing.value.schedules?.[conn.id]).join(" / "),
    onConfigure: () => { scheduleConnection.value = conn; },
  };
}

function triggerOAuthConnection() {
  if (providerId.value === "antigravity") { showAgRiskModal.value = true; return; }
  if (providerId.value === "xiaomi-mimo") { showXiaomiMimoModal.value = true; return; }
  if (isOAuth.value) { showOAuthModal.value = true; return; }
  addConnectionError.value = "";
  showAddApiKeyModal.value = true;
}
function triggerApiKeyConnection() { addConnectionError.value = ""; showAddApiKeyModal.value = true; }
// ponytail: handleSaveApiKey asal — POST /api/providers {provider, ...formData}; sukses refetch + tutup, gagal tampilkan error server.
async function handleSaveApiKey(data) {
  addConnectionError.value = "";
  try {
    const res = await fetch("/api/providers", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ provider: providerId.value, ...data }),
    });
    const body = await res.json().catch(() => null);
    if (res.ok) {
      await fetchDetailConnections();
      showAddApiKeyModal.value = false;
      return;
    }
    addConnectionError.value = body?.error || "Failed to save connection";
  } catch {
    addConnectionError.value = "Failed to save connection";
  }
}
function triggerAddConnection() {
  if (isOAuth.value) { triggerOAuthConnection(); return; }
  triggerApiKeyConnection();
}
function handleAgRiskConfirm() {
  showAgRiskModal.value = false;
  if (isOAuth.value) { showOAuthModal.value = true; return; }
  triggerApiKeyConnection();
}
function handleOAuthSuccess() { showOAuthModal.value = false; reconnectConnectionId.value = null; }
function closeOAuthModal() { showOAuthModal.value = false; reconnectConnectionId.value = null; }
function handleReconnect(conn) { showEditModal.value = false; reconnectConnectionId.value = conn.id; showOAuthModal.value = true; }

function handleSwapPriority(index1, index2) {
  if (index2 < 0 || index2 >= connections.value.length) return;
  const next = [...connections.value];
  [next[index1], next[index2]] = [next[index2], next[index1]];
  connections.value = next.map((c, idx) => ({ ...c, priority: idx + 1 }));
}
async function handleUpdateConnectionStatus(id, isActive) {
  const snapshot = connections.value;
  connections.value = connections.value.map((c) => (c.id === id ? { ...c, isActive } : c));
  try {
    const res = await fetch(`/api/connections/${encodeURIComponent(id)}`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ isActive }),
    });
    if (!res.ok) throw new Error("update failed");
  } catch {
    connections.value = snapshot;
  }
}
async function handleUpdateProxy(connId, proxyPoolId) {
  const snapshot = connections.value;
  connections.value = connections.value.map((c) =>
    c.id === connId ? { ...c, providerSpecificData: { ...c.providerSpecificData, proxyPoolId: proxyPoolId || null } } : c,
  );
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(connId)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ proxyPoolId: proxyPoolId || null }) });
    if (!res.ok) connections.value = snapshot;
  } catch { connections.value = snapshot; }
}
function openEdit(conn) { selectedConnection.value = conn; showEditModal.value = true; }
function handleDelete(id) {
  confirmState.value = {
    title: "Delete Connection",
    message: "Delete this connection?",
    onConfirm: async () => {
      confirmState.value = null;
      try {
        const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "DELETE", credentials: "same-origin" });
        if (res.ok) connections.value = connections.value.filter((c) => c.id !== id);
      } catch { /* ponytail: gagal diam seperti asal */ }
    },
  };
}
function handleBulkDelete() {
  const count = selectedConnectionIds.value.length;
  if (count === 0) return;
  const ids = [...selectedConnectionIds.value];
  confirmState.value = {
    title: `Delete ${count} Connection${count > 1 ? "s" : ""}`,
    message: `Delete ${count} connection${count > 1 ? "s" : ""}? This cannot be undone.`,
    onConfirm: () => {
      confirmState.value = null;
      connections.value = connections.value.filter((c) => !ids.includes(c.id));
      selectedConnectionIds.value = [];
    },
  };
}
function toggleSelectConnection(id) {
  selectedConnectionIds.value = selectedConnectionIds.value.includes(id)
    ? selectedConnectionIds.value.filter((x) => x !== id)
    : [...selectedConnectionIds.value, id];
}
function toggleSelectAllConnections() {
  selectedConnectionIds.value = allSelected.value ? [] : connections.value.map((c) => c.id);
}
function clearSelection() { selectedConnectionIds.value = []; bulkProxyPoolId.value = "__none__"; }
function openBulkProxyModal() {
  if (selectedConnections.value.length === 0) return;
  const unique = [...new Set(selectedConnections.value.map((c) => c.providerSpecificData?.proxyPoolId || "__none__"))];
  bulkProxyPoolId.value = unique.length === 1 ? unique[0] : "__none__";
  showBulkProxyModal.value = true;
}
function closeBulkProxyModal() { if (!bulkUpdatingProxy.value) showBulkProxyModal.value = false; }
// ponytail: apply-proxy asal memperbarui connection via API -> hanya state lokal baris ini.
function applyProxyAssignments(assignments) {
  for (const { connectionId, proxyPoolId } of assignments) handleUpdateProxy(connectionId, proxyPoolId);
  showBulkProxyModal.value = false;
}
function handleApplySinglePool(proxyPoolId) {
  applyProxyAssignments(connections.value.map((c) => ({ connectionId: c.id, proxyPoolId })));
}
function handleApplyOneToOne() {
  if (activePools.value.length === 0) return;
  applyProxyAssignments(connections.value.map((c, i) => ({ connectionId: c.id, proxyPoolId: activePools.value[i % activePools.value.length].id })));
}
function onRoundRobinToggle(enabled) {
  providerStrategy.value = enabled ? "round-robin" : null;
  if (enabled && !providerStickyLimit.value) providerStickyLimit.value = "1";
}
const stopOneByOneRef = { current: false };
async function fetchAliasesPage() {
  try {
    const res = await fetch("/api/models/alias", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json().catch(() => ({}));
    modelAliases.value = data.aliases || {};
  } catch { /* ponytail: gagal fetch pertahankan state lokal */ }
}
async function fetchCustomModelsPage() {
  try {
    const res = await fetch("/api/models/custom", { cache: "no-store", credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json().catch(() => ({}));
    customModels.value = Array.isArray(data.models) ? data.models : [];
  } catch { /* ponytail: gagal fetch pertahankan state lokal */ }
}
async function handleDeleteAliasPage(alias) {
  try {
    const res = await fetch(`/api/models/alias?alias=${encodeURIComponent(alias)}`, { method: "DELETE", credentials: "same-origin" });
    if (res.ok) await fetchAliasesPage();
  } catch { /* ponytail: gagal diam seperti asal */ }
}
async function handleAddCustomModelPage(modelId, type = "llm", providerAliasOverride = providerStorageAlias.value, caps, transport) {
  const res = await fetch("/api/models/custom", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerAlias: providerAliasOverride, id: modelId, type, ...(caps ? { caps } : {}), ...(transport ? { transport } : {}) }) });
  if (res.ok) { await fetchCustomModelsPage(); window.dispatchEvent(new CustomEvent("customModelChanged")); }
  else { const data = await res.json().catch(() => ({})); throw new Error(data.error || "Failed to add custom model"); }
}
async function handleDeleteCustomModelPage(modelId, type = "llm", providerAliasOverride = providerStorageAlias.value) {
  try {
    const params = new URLSearchParams({ providerAlias: providerAliasOverride, id: modelId, type });
    const res = await fetch(`/api/models/custom?${params}`, { method: "DELETE", credentials: "same-origin" });
    if (res.ok) { await fetchCustomModelsPage(); window.dispatchEvent(new CustomEvent("customModelChanged")); }
  } catch { /* ponytail: gagal diam seperti asal */ }
}
async function handleSaveCustomFromModal(cleanId, type, caps, transport) {
  await handleAddCustomModelPage(cleanId, type, providerStorageAlias.value, caps, transport);
  showAddCustomModel.value = false;
}
async function handleUpdateConnectionPage(payload) {
  const id = selectedConnection.value?.id;
  if (!id) return;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
    if (res.ok) { showEditModal.value = false; await fetchDetailConnections(); }
    else { const data = await res.json().catch(() => ({})); modelsTestError.value = data.error || "Failed to update connection"; }
  } catch { modelsTestError.value = "Failed to update connection"; }
}
async function handleUpdateNodePage(payload) {
  try {
    const res = await fetch(`/api/provider-nodes/${encodeURIComponent(String(providerId.value))}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { showEditNodeModal.value = false; await fetchDetailConnections(); }
    else modelsTestError.value = data.error || "Failed to update provider node";
  } catch { modelsTestError.value = "Failed to update provider node"; }
}
async function handleTestModel(modelId) {
  if (testingModelIds.value.has(modelId)) return;
  testingModelIds.value = new Set(testingModelIds.value).add(modelId);
  try {
    const res = await fetch("/api/models/test", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ model: `${providerStorageAlias.value}/${modelId}` }) });
    const data = await res.json().catch(() => ({}));
    modelTestResults.value = { ...modelTestResults.value, [modelId]: data.ok ? "ok" : "error" };
    modelsTestError.value = data.ok ? "" : (data.error || "Model not reachable");
  } catch { modelTestResults.value = { ...modelTestResults.value, [modelId]: "error" }; modelsTestError.value = "Network error"; }
  finally { const next = new Set(testingModelIds.value); next.delete(modelId); testingModelIds.value = next; }
}
async function handleRunOneByOneTest() {
  if (oneByOneRunning.value || connections.value.length === 0) return;
  const queuedState = Object.fromEntries(connections.value.map((c) => [c.id, { state: "queued", error: null }]));
  stopOneByOneRef.current = false;
  oneByOneRunning.value = true; oneByOneStopping.value = false; oneByOneCurrentConnectionId.value = null;
  oneByOneResults.value = queuedState;
  oneByOneSummary.value = { total: connections.value.length, completed: 0, passed: 0, failed: 0, stopped: false };
  let passed = 0; let failed = 0;
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  try {
    for (let index = 0; index < connections.value.length; index += 1) {
      if (stopOneByOneRef.current) { oneByOneSummary.value = { total: connections.value.length, completed: index, passed, failed, stopped: true }; break; }
      const connection = connections.value[index];
      oneByOneCurrentConnectionId.value = connection.id;
      oneByOneResults.value = { ...oneByOneResults.value, [connection.id]: { state: "testing", error: null } };
      try {
        const res = await fetch(`/api/providers/${encodeURIComponent(connection.id)}/test`, { method: "POST", credentials: "same-origin" });
        const data = await res.json().catch(() => ({}));
        const valid = !!data.valid;
        if (valid) passed += 1; else failed += 1;
        oneByOneResults.value = { ...oneByOneResults.value, [connection.id]: { state: valid ? "success" : "failed", error: valid ? null : (data.error || null) } };
      } catch (error) {
        failed += 1;
        oneByOneResults.value = { ...oneByOneResults.value, [connection.id]: { state: "failed", error: error?.message || "Test failed" } };
      }
      oneByOneSummary.value = { total: connections.value.length, completed: index + 1, passed, failed, stopped: false };
      if (index < connections.value.length - 1) await sleep(300);
    }
  } finally {
    oneByOneCurrentConnectionId.value = null;
    oneByOneRunning.value = false; oneByOneStopping.value = false;
  }
}
function handleStopOneByOneTest() {
  if (!oneByOneRunning.value) return;
  stopOneByOneRef.current = true;
  oneByOneStopping.value = true;
}
async function handleImportQoderModels() {
  if (importingQoderModels.value) return;
  const activeConnection = connections.value.find((c) => c.isActive !== false);
  if (!activeConnection) { window.alert("Please add an active Qoder connection first"); return; }
  importingQoderModels.value = true;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(activeConnection.id)}/models`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { window.alert(data.error || "Failed to fetch models"); return; }
    const models = Array.isArray(data.models) ? data.models : [];
    if (!models.length) { window.alert("No models returned"); return; }
    for (const model of models) {
      const id = String(model.id || "").replace(/^(qoder-cn|qoder)\//, "");
      if (!id) continue;
      const saved = await fetch("/api/models/custom", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerAlias: providerStorageAlias.value, id, type: "llm", name: model.name || id }) });
      if (!saved.ok) { const error = await saved.json().catch(() => ({})); throw new Error(error.error || "Failed to save model"); }
    }
    await fetchCustomModelsPage();
    window.dispatchEvent(new CustomEvent("customModelChanged"));
    window.alert(`Successfully updated ${models.length} models`);
  } catch (error) { window.alert(`Error fetching models: ${error?.message || error}`); }
  finally { importingQoderModels.value = false; }
}
async function handleImportClineModels() {
  if (importingClineModels.value) return;
  const activeConnection = connections.value.find((c) => c.isActive !== false);
  if (!activeConnection) { window.alert("Please add an active Cline connection first"); return; }
  importingClineModels.value = true;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(activeConnection.id)}/models`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { window.alert(data.error || "Failed to fetch models"); return; }
    const models = Array.isArray(data.models) ? data.models : [];
    if (!models.length) { window.alert("No models returned"); return; }
    let importedCount = 0;
    for (const model of models) {
      const modelId = model.id || model.name;
      if (!modelId) continue;
      const alreadyExists = customModels.value.some((e) => e.providerAlias === providerStorageAlias.value && e.id === modelId && (e.kind || e.type || "llm") === "llm") || Object.values(modelAliases.value).includes(`${providerStorageAlias.value}/${modelId}`);
      if (alreadyExists) continue;
      await handleAddCustomModelPage(modelId, "llm", providerStorageAlias.value);
      importedCount += 1;
    }
    if (importedCount === 0) window.alert("All models already exist, no new models added");
    else window.alert(`Successfully added ${importedCount} models`);
  } catch (error) { window.alert(`Error fetching models: ${error?.message || error}`); }
  finally { importingClineModels.value = false; }
}
function postDisabled(ids) {
  return fetch("/api/models/disabled", {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ providerAlias: providerStorageAlias.value, ids: [...ids] }),
  }).then((r) => (r.ok ? true : Promise.reject(new Error("disabled failed"))));
}
async function handleDisableModel(modelId) {
  const snapshot = [...disabledModelIds.value];
  if (!disabledModelIds.value.includes(modelId)) disabledModelIds.value = [...disabledModelIds.value, modelId];
  try {
    await postDisabled([modelId]);
  } catch {
    disabledModelIds.value = snapshot;
  }
}
async function handleEnableModel(modelId) {
  const snapshot = [...disabledModelIds.value];
  disabledModelIds.value = disabledModelIds.value.filter((id) => id !== modelId);
  try {
    const res = await fetch(`/api/models/disabled?providerAlias=${encodeURIComponent(providerStorageAlias.value)}&id=${encodeURIComponent(modelId)}`, { method: "DELETE", credentials: "same-origin" });
    if (!res.ok) throw new Error("restore failed");
  } catch {
    disabledModelIds.value = snapshot;
  }
}
function handleDisableAll(ids) {
  if (!ids.length) return;
  confirmState.value = {
    title: "Disable All Models",
    message: `Disable all ${ids.length} model(s)?`,
    onConfirm: async () => {
      confirmState.value = null;
      const snapshot = [...disabledModelIds.value];
      disabledModelIds.value = [...new Set([...disabledModelIds.value, ...ids])];
      try {
        await postDisabled(ids);
      } catch {
        disabledModelIds.value = snapshot;
      }
    },
  };
}
async function handleEnableAll() {
  const snapshot = [...disabledModelIds.value];
  if (!snapshot.length) return;
  disabledModelIds.value = [];
  try {
    const res = await fetch(`/api/models/disabled?providerAlias=${encodeURIComponent(providerStorageAlias.value)}&ids=${encodeURIComponent(JSON.stringify(snapshot))}`, { method: "DELETE", credentials: "same-origin" });
    if (!res.ok) throw new Error("restore all failed");
  } catch {
    disabledModelIds.value = snapshot;
  }
}
function handleDeleteNode() {
  confirmState.value = {
    title: "Delete Compatible Node",
    message: `Delete this ${isAnthropicCompatible.value ? "Anthropic" : "OpenAI"} Compatible node?`,
    onConfirm: () => {
      confirmState.value = null;
      router.push("/dashboard/providers");
    },
  };
}
function handleSaveAutoPing(connectionId, result) {
  autoPing.value = {
    ...autoPing.value,
    connections: { ...autoPing.value.connections, [connectionId]: result.reactive },
    schedules: { ...autoPing.value.schedules, [connectionId]: result.schedule },
  };
  scheduleConnection.value = null;
}
function handleThinkingModeChange(value) { thinkingMode.value = value; }
function existingAliasFor(model) {
  const full = `${providerStorageAlias.value}/${model.id}`;
  const old = `${providerId.value}/${model.id}`;
  return Object.entries(modelAliases.value).find(([, m]) => m === full || m === old)?.[0];
}
const suggestedNotAdded = computed(() => {
  if (!suggestedModels.value.length) return [];
  const added = new Set([...Object.values(modelAliases.value), ...customModelRows.value.map((r) => r.fullModel)]);
  const hardcoded = new Set(models.value.map((m) => m.id));
  return suggestedModels.value.filter((m) => !added.has(`${providerStorageAlias.value}/${m.id}`) && !hardcoded.has(m.id));
});
const allModelIds = computed(() => [...allModels.value].map((m) => m.id));
const activeModelIds = computed(() => allModelIds.value.filter((id) => !disabledModelIds.value.includes(id)));
</script>

<template>
  <div v-if="providerNodesLoading" class="text-center py-20 text-sm text-text-muted">Loading provider...</div>
  <div v-else-if="providerNodesError" role="alert" class="text-center py-20 text-sm text-red-700 dark:text-red-400">{{ providerNodesError }}</div>
  <div v-else-if="providerNotFound" class="text-center py-20">
    <p class="text-text-muted">Provider not found</p>
    <RouterLink to="/dashboard/providers" class="text-primary mt-4 inline-block">Back to Providers</RouterLink>
  </div>

  <div v-else class="flex min-w-0 flex-col gap-6 px-1 sm:gap-8 sm:px-0">
    <!-- Header -->
    <div class="min-w-0">
      <RouterLink to="/dashboard/providers" class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary transition-colors mb-4">
        <span class="material-symbols-outlined text-lg">arrow_back</span>
        Back to Providers
      </RouterLink>
      <div class="flex min-w-0 items-center gap-3 sm:gap-4">
        <div class="flex size-12 shrink-0 items-center justify-center rounded-lg" :style="{ backgroundColor: `${providerInfo.color}15` }">
          <span v-if="headerImgError || !headerIconPath" class="text-sm font-bold" :style="{ color: providerInfo.color }">
            {{ providerInfo.textIcon || providerInfo.id.slice(0, 2).toUpperCase() }}
          </span>
          <ProviderIcon
            v-else
            :src="headerIconPath"
            :alt="providerInfo.name"
            :size="48"
            class-name="max-h-12 max-w-12 rounded-lg object-contain"
            :fallback-text="providerInfo.textIcon || providerInfo.id.slice(0, 2).toUpperCase()"
            :fallback-color="providerInfo.color"
          />
        </div>
        <div class="min-w-0">
          <div class="flex items-center gap-3 flex-wrap">
            <h1 class="truncate text-2xl font-semibold tracking-tight sm:text-3xl">{{ providerInfo.name }}</h1>
            <a
              v-if="providerInfo.notice?.apiKeyUrl || providerInfo.notice?.signupUrl || providerInfo.website"
              :href="providerInfo.notice?.apiKeyUrl || providerInfo.notice?.signupUrl || providerInfo.website"
              target="_blank"
              rel="noopener noreferrer"
              class="text-xs text-primary hover:underline inline-flex items-center gap-1"
            >
              <span class="material-symbols-outlined text-sm">open_in_new</span>
              {{ providerInfo.notice?.apiKeyUrl ? "Get API Key" : "Sign up / Learn more" }}
            </a>
          </div>
          <p class="text-text-muted">{{ connections.length }} connection{{ connections.length === 1 ? "" : "s" }}</p>
        </div>
      </div>
    </div>

    <!-- ponytail: deprecated notice asal dari registry providerInfo; preview katalog tidak membawa teks ini. -->

    <!-- Compatible node details -->
    <Card v-if="isCompatible && providerNode">
      <div class="mb-4 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div class="min-w-0">
          <h2 class="text-lg font-semibold">{{ isAnthropicCompatible ? "Anthropic Compatible Details" : "OpenAI Compatible Details" }}</h2>
          <p class="break-all text-sm text-text-muted">
            {{ isAnthropicCompatible ? "Messages API" : providerNode.apiType === "responses" ? "Responses API" : "Chat Completions" }} ·
            {{ (providerNode.baseUrl || "").replace(/\/$/, "") }}/{{ isAnthropicCompatible ? "messages" : providerNode.apiType === "responses" ? "responses" : "chat/completions" }}
          </p>
        </div>
        <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
          <Button size="sm" icon="add" class-name="w-full sm:w-auto" @click="addConnectionError = ''; showAddApiKeyModal = true">Add API Key</Button>
          <Button size="sm" variant="secondary" icon="edit" class-name="w-full sm:w-auto" @click="showEditNodeModal = true">Edit</Button>
          <!-- ponytail: Delete node masih confirm lokal lalu kembali ke list TANPA fetch — route DELETE /api/provider-nodes/{id} terdaftar di proxy.rs; wire butuh keputusan navigasi (di luar audit komentar ini, lihat laporan). -->
          <Button size="sm" variant="secondary" icon="delete" class-name="w-full sm:w-auto" @click="handleDeleteNode">Delete</Button>
        </div>
      </div>
    </Card>

    <!-- Connections -->
    <div v-if="isFreeNoAuth">
      <NoAuthProxyCard :provider-id="providerId" :proxy-pools="proxyPools" />
    </div>
    <Card v-else>
      <div class="mb-4 flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <h2 class="text-lg font-semibold">Connections</h2>
        <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:gap-2">
          <Button v-if="connections.length > 0 && proxyPools.length > 0" size="sm" variant="secondary" icon="lan" @click="openBulkProxyModal">
            Apply Proxy
          </Button>
          <template v-if="connections.length > 0">
            <Button v-if="selectedConnectionIds.length > 0" size="sm" variant="secondary" icon="delete" @click="handleBulkDelete">
              Delete Selected ({{ selectedConnectionIds.length }})
            </Button>
            <!-- ponytail: Test One-by-One nyata POST /api/providers/{id}/test per connection (handleRunOneByOneTest). -->
            <Button size="sm" variant="secondary" icon="sync" :disabled="oneByOneRunning" @click="handleRunOneByOneTest">
              {{ oneByOneRunning ? "Testing One-by-One..." : "Test One-by-One" }}
            </Button>
            <Button v-if="oneByOneRunning" size="sm" variant="ghost" icon="stop" :disabled="oneByOneStopping" @click="handleStopOneByOneTest">
              {{ oneByOneStopping ? "Stopping..." : "Stop" }}
            </Button>
          </template>
          <div class="flex h-9 flex-wrap items-center gap-2">
            <span class="text-[11px] text-text-muted font-medium">Round Robin</span>
            <Toggle :checked="providerStrategy === 'round-robin'" @change="onRoundRobinToggle" />
            <div v-if="providerStrategy === 'round-robin'" class="flex items-center gap-1.5">
              <span class="text-[11px] text-text-muted">Sticky:</span>
              <input
                type="number"
                min="1"
                :value="providerStickyLimit"
                placeholder="1"
                class="h-8 w-14 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:border-brand-500/40"
                @input="providerStickyLimit = $event.target.value"
              />
            </div>
          </div>
        </div>
      </div>

      <div v-if="connections.length === 0" class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex items-center gap-3">
          <div class="inline-flex items-center justify-center w-9 h-9 rounded-full bg-primary/10 text-primary shrink-0">
            <span class="material-symbols-outlined text-[18px]">{{ isOAuth ? "lock" : "key" }}</span>
          </div>
          <div class="min-w-0">
            <p class="text-sm text-text-muted">No connections yet</p>
            <p v-if="hasDualAuthModes" class="text-xs text-text-muted">Choose {{ oauthConnectionLabel }} or {{ apiKeyConnectionLabel }}.</p>
          </div>
        </div>
        <div class="flex gap-2">
          <template v-if="hasDualAuthModes">
            <Button size="sm" icon="lock" variant="secondary" @click="triggerOAuthConnection">{{ oauthConnectionLabel }}</Button>
            <Button size="sm" icon="key" @click="triggerApiKeyConnection">{{ apiKeyConnectionLabel }}</Button>
          </template>
          <template v-else>
            <WebLoginButton v-if="!isCompatible && WEB_LOGIN_PROVIDERS.has(providerId)" :provider-id="providerId" :on-connected="fetchDetailConnections" />
            <MinimaxLeaseButton v-if="!isCompatible && MCODE_LEASE_PROVIDERS.has(providerId)" :provider-id="providerId" :on-connected="fetchDetailConnections" />
            <Button v-if="!isCompatible && providerId === 'iflow'" size="sm" icon="cookie" variant="secondary" @click="showIFlowCookieModal = true">Cookie</Button>
            <Button v-if="providerId === 'codex'" size="sm" icon="playlist_add" variant="secondary" @click="showBulkImportCodex = true">Bulk Add</Button>
            <Button v-if="providerId === 'grok-cli'" size="sm" icon="playlist_add" variant="secondary" @click="showBulkImportGrokCli = true">Bulk Add</Button>
            <Button size="sm" icon="add" @click="triggerAddConnection">
              {{ isCompatible ? "Add API Key" : providerId === "iflow" ? "OAuth" : "Add Connection" }}
            </Button>
          </template>
        </div>
      </div>

      <template v-else>
        <div v-if="oneByOneSummary" class="mb-4 rounded-lg border border-black/10 bg-black/[0.02] px-3 py-2 text-xs text-text-muted dark:border-white/10 dark:bg-white/[0.03]">
          <div class="flex flex-wrap items-center gap-3">
            <span>Total: {{ oneByOneSummary.total }}</span>
            <span>Completed: {{ oneByOneSummary.completed }}</span>
            <span>Passed: {{ oneByOneSummary.passed }}</span>
            <span>Failed: {{ oneByOneSummary.failed }}</span>
            <span v-if="oneByOneSummary.stopped" class="text-amber-600 dark:text-amber-400">Stopped</span>
            <span v-if="oneByOneRunning && oneByOneCurrentConnectionId">
              Running: {{ connections.find((c) => c.id === oneByOneCurrentConnectionId)?.name || oneByOneCurrentConnectionId }}
            </span>
          </div>
        </div>
        <div v-if="connections.length > 0" class="mb-3 flex items-center gap-2 border-b border-black/[0.03] pb-2 dark:border-white/[0.03]">
          <label class="flex cursor-pointer items-center gap-1.5 text-xs text-text-muted hover:text-primary">
            <input
              type="checkbox"
              :checked="allSelected"
              class="h-3.5 w-3.5 rounded border-gray-300 text-primary focus:ring-primary"
              @change="toggleSelectAllConnections"
            />
            Select All
          </label>
        </div>

        <div class="flex min-w-0 flex-col divide-y divide-black/[0.03] dark:divide-white/[0.03] max-h-[500px] overflow-y-auto pr-1">
          <div v-for="(conn, index) in connections" :key="conn.id" class="flex min-w-0 items-stretch">
            <div class="flex shrink-0 items-start pl-1 pt-3 sm:items-center sm:pl-2 sm:pt-0">
              <input
                type="checkbox"
                :checked="selectedConnectionIds.includes(conn.id)"
                class="h-4 w-4 rounded border-gray-300 text-primary focus:ring-primary"
                @change="toggleSelectConnection(conn.id)"
              />
            </div>
            <div class="flex-1 min-w-0">
              <ConnectionRow
                :connection="conn"
                :proxy-pools="proxyPools"
                :is-o-auth="isOAuth"
                :is-first="index === 0"
                :is-last="index === connections.length - 1"
                :on-move-up="() => handleSwapPriority(index, index - 1)"
                :on-move-down="() => handleSwapPriority(index, index + 1)"
                :on-toggle-active="(isActive) => handleUpdateConnectionStatus(conn.id, isActive)"
                :auto-ping="autoPingFor(conn)"
                :on-update-proxy="(proxyPoolId) => handleUpdateProxy(conn.id, proxyPoolId)"
                :on-edit="() => openEdit(conn)"
                :on-delete="() => handleDelete(conn.id)"
                :one-by-one-status="oneByOneResults[conn.id] || null"
              />
            </div>
          </div>
        </div>

        <div v-if="!isCompatible" class="mt-4 grid grid-cols-1 gap-2 sm:flex">
          <WebLoginButton v-if="WEB_LOGIN_PROVIDERS.has(providerId)" :provider-id="providerId" :on-connected="fetchDetailConnections" />
          <MinimaxLeaseButton v-if="MCODE_LEASE_PROVIDERS.has(providerId)" :provider-id="providerId" :on-connected="fetchDetailConnections" />
          <Button v-if="providerId === 'iflow'" size="sm" icon="cookie" variant="secondary" title="Add connection using browser cookie" class-name="w-full sm:w-auto" @click="showIFlowCookieModal = true">Cookie</Button>
          <Button v-if="providerId === 'codex'" size="sm" icon="playlist_add" variant="secondary" title="Bulk import codex accounts from JSON" class-name="w-full sm:w-auto" @click="showBulkImportCodex = true">Bulk Add</Button>
          <Button v-if="providerId === 'grok-cli'" size="sm" icon="playlist_add" variant="secondary" title="Bulk import Grok CLI accounts from JSON" class-name="w-full sm:w-auto" @click="showBulkImportGrokCli = true">Bulk Add</Button>
          <template v-if="hasDualAuthModes">
            <Button size="sm" icon="lock" variant="secondary" class-name="w-full sm:w-auto" @click="triggerOAuthConnection">{{ oauthConnectionLabel }}</Button>
            <Button size="sm" icon="key" class-name="w-full sm:w-auto" @click="triggerApiKeyConnection">{{ apiKeyConnectionLabel }}</Button>
          </template>
          <Button v-else size="sm" icon="add" class-name="w-full sm:w-auto" @click="triggerAddConnection">Add</Button>
        </div>
      </template>
    </Card>

    <CustomConfigCard :provider-id="providerId" />

    <!-- Models -->
    <Card>
      <div class="mb-4 flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex items-center gap-3">
          <h2 class="flex h-9 items-center text-lg font-semibold">Available Models</h2>
          <div v-if="providerThinkingLevels" class="relative">
            <!-- ponytail: Select thinking-mode lokal dipertahankan (pill h-9 khusus, bukan Select shared) — thinking-save asal memanggil API settings; static preview -> state lokal saja. -->
            <select
              :value="thinkingMode"
              title="Appends (level) suffix to copied model names"
              class="h-9 cursor-pointer appearance-none rounded-[14px] lg-inset pl-3 pr-8 text-sm text-text-main focus:outline-none"
              @change="handleThinkingModeChange($event.target.value)"
            >
              <option v-for="opt in providerThinkingLevels" :key="opt" :value="opt">{{ `Thinking: ${opt.charAt(0).toUpperCase() + opt.slice(1)}` }}</option>
            </select>
            <span aria-hidden="true" class="material-symbols-outlined pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-[18px] text-text-muted">expand_more</span>
          </div>
        </div>
        <div v-if="!isCompatible" class="flex gap-2">
          <Button v-if="disabledModelIds.length > 0" size="sm" variant="secondary" icon="restart_alt" @click="handleEnableAll">Active All</Button>
          <Button v-if="activeModelIds.length > 0" size="sm" variant="secondary" icon="block" @click="handleDisableAll(activeModelIds)">Disable All</Button>
        </div>
      </div>
      <div v-if="modelsTestError" class="mb-3">
        <p class="text-xs text-red-500 break-words">{{ modelsTestError }}</p>
      </div>
      <p v-if="providerId === 'zed' && liveModelsError" class="text-xs text-red-500 mb-3 break-words">{{ liveModelsError }}</p>

      <CompatibleModelsSection
        v-if="isCompatible"
        :provider-storage-alias="providerStorageAlias"
        :provider-display-alias="providerDisplayAlias"
        :model-aliases="modelAliases"
        :custom-models="customModels"
        :copied="copied"
        :on-copy="copy"
        :on-delete-alias="handleDeleteAliasPage"
        :on-add-custom-model="(modelId) => handleAddCustomModelPage(modelId, 'llm', providerStorageAlias)"
        :on-delete-custom-model="(modelId) => handleDeleteCustomModelPage(modelId, 'llm', providerStorageAlias)"
        :connections="connections"
        :is-anthropic="isAnthropicCompatible"
      />

      <div v-else class="flex flex-wrap gap-3">
        <ModelRow
          v-for="model in customModelRows"
          :key="`${model.source}-${model.fullModel}`"
          :model="{ id: model.id, name: model.name }"
          :full-model="`${providerDisplayAlias}/${model.id}`"
          :copied="copied"
          :on-copy="copy"
          :on-delete-alias="handleDeleteAliasPage"
          :test-status="modelTestResults[model.id]"
          :on-test="connections.length > 0 || isFreeNoAuth ? () => handleTestModel(model.id) : undefined"
          :is-testing="testingModelIds.has(model.id)"
          is-custom
          :is-free="false"
          :caps="capsForModel(model.id)"
          :thinking-suffix="resolveThinkingSuffix(model.id)"
        />
        <ModelRow
          v-for="model in displayModels"
          :key="model.id"
          :model="model"
          :full-model="`${providerDisplayAlias}/${model.id}`"
          :copied="copied"
          :on-copy="copy"
          :on-delete-alias="handleDeleteAliasPage"
          :test-status="modelTestResults[model.id]"
          :on-test="connections.length > 0 || isFreeNoAuth ? () => handleTestModel(model.id) : undefined"
          :is-testing="testingModelIds.has(model.id)"
          :is-free="!!model.isFree"
          :on-disable="() => handleDisableModel(model.id)"
          :caps="capsForModel(model.id)"
          :thinking-suffix="resolveThinkingSuffix(model.id)"
        />

        <button
          type="button"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-primary/40 px-3 py-2 text-xs text-primary transition-colors hover:border-primary hover:bg-primary/5 sm:w-auto"
          @click="showAddCustomModel = true"
        >
          <span class="material-symbols-outlined text-sm">add</span>
          Add Model
        </button>

        <!-- ponytail: Import Qoder/Cline nyata memuat /api/providers/{id}/models lalu POST /api/models/custom (handleImportQoderModels/handleImportClineModels). -->
        <button
          v-if="(providerId === 'qoder' || providerId === 'qoder-cn') && connections.some((c) => c.isActive !== false)"
          type="button"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-blue-500/40 px-3 py-2 text-xs text-blue-600 dark:text-blue-400 transition-colors hover:border-blue-500 hover:bg-blue-500/5 sm:w-auto disabled:opacity-50 disabled:cursor-not-allowed"
          @click="handleImportQoderModels"
        >
          <span class="material-symbols-outlined text-sm" :style="importingQoderModels ? { animation: 'spin 1s linear infinite' } : undefined">
            {{ importingQoderModels ? "progress_activity" : "download" }}
          </span>
          {{ importingQoderModels ? "Fetching..." : "Fetch Qoder Models" }}
        </button>
        <button
          v-if="(providerId === 'cline' || providerId === 'clinepass') && connections.some((c) => c.isActive !== false)"
          type="button"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-blue-500/40 px-3 py-2 text-xs text-blue-600 dark:text-blue-400 transition-colors hover:border-blue-500 hover:bg-blue-500/5 sm:w-auto disabled:opacity-50 disabled:cursor-not-allowed"
          @click="handleImportClineModels"
        >
          <span class="material-symbols-outlined text-sm" :style="importingClineModels ? { animation: 'spin 1s linear infinite' } : undefined">
            {{ importingClineModels ? "progress_activity" : "download" }}
          </span>
          {{ importingClineModels ? "Fetching..." : "Import from /models" }}
        </button>

        <div v-if="suggestedNotAdded.length > 0" class="w-full mt-2">
          <p class="text-xs text-text-muted mb-2">Suggested free models (≥200k context):</p>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="m in suggestedNotAdded"
              :key="m.id"
              type="button"
              class="flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-black/10 dark:border-white/10 text-xs text-text-muted hover:text-primary hover:border-primary/40 hover:bg-primary/5 transition-colors"
              :title="`${m.name} · ${m.contextLength ? `${(m.contextLength / 1000).toFixed(0)}k ctx` : ''}`"
              @click="handleAddCustomModelPage(m.id, 'llm', providerStorageAlias)"
            >
              <span class="material-symbols-outlined text-[13px]">add</span>
              {{ String(m.id).split("/").pop() }}
            </button>
          </div>
        </div>

        <div v-if="disabledDisplayModels.length > 0" class="w-full mt-2">
          <p class="text-xs text-text-muted mb-2">Disabled models ({{ disabledDisplayModels.length }}):</p>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="m in disabledDisplayModels"
              :key="m.id"
              type="button"
              class="flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-dashed border-black/10 dark:border-white/10 text-xs text-text-muted hover:text-primary hover:border-primary/40 hover:bg-primary/5 transition-colors"
              title="Restore model"
              @click="handleEnableModel(m.id)"
            >
              <span class="material-symbols-outlined text-[13px]">add</span>
              {{ m.id }}
            </button>
          </div>
        </div>
      </div>
    </Card>

    <!-- Bulk proxy modal -->
    <Modal :is-open="showBulkProxyModal" :title="`Apply Proxy (${connections.length} connections)`" @close="closeBulkProxyModal">
      <div class="flex flex-col gap-3">
        <div class="flex flex-col">
          <button
            type="button"
            :disabled="bulkUpdatingProxy || activePools.length === 0"
            class="flex items-center gap-2 rounded-lg px-3 py-2 text-left transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.04] disabled:cursor-not-allowed disabled:opacity-50"
            @click="handleApplyOneToOne"
          >
            <span class="material-symbols-outlined text-text-muted text-[18px]">sync_alt</span>
            <span class="text-sm text-text-main">One-to-one (rotate)</span>
          </button>
          <button
            type="button"
            :disabled="bulkUpdatingProxy"
            class="flex items-center gap-2 rounded-lg px-3 py-2 text-left transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.04] disabled:cursor-not-allowed disabled:opacity-50"
            @click="handleApplySinglePool(null)"
          >
            <span class="material-symbols-outlined text-text-muted text-[18px]">link_off</span>
            <span class="text-sm text-text-main">None (unbind all)</span>
          </button>
          <button
            v-for="pool in proxyPools"
            :key="pool.id"
            type="button"
            :disabled="bulkUpdatingProxy || pool.isActive !== true"
            class="flex items-center gap-2 rounded-lg px-3 py-2 text-left transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.04] disabled:cursor-not-allowed disabled:opacity-50"
            @click="handleApplySinglePool(pool.id)"
          >
            <span class="material-symbols-outlined text-text-muted text-[18px]">lan</span>
            <span class="truncate text-sm text-text-main">{{ pool.name }}</span>
            <span v-if="pool.isActive !== true" class="text-[10px] text-text-muted">(inactive)</span>
          </button>
        </div>
        <p v-if="bulkUpdatingProxy" class="text-xs text-text-muted">Applying...</p>
        <Button variant="ghost" full-width :disabled="bulkUpdatingProxy" @click="closeBulkProxyModal">Cancel</Button>
      </div>
    </Modal>

    <!-- Modals -->
    <KiroOAuthWrapper v-if="providerId === 'kiro'" :is-open="showOAuthModal" :provider-info="providerInfo || undefined" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />
    <CursorAuthModal v-else-if="providerId === 'cursor'" :is-open="showOAuthModal" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />
    <ZedAuthModal v-else-if="providerId === 'zed'" :is-open="showOAuthModal" :provider-info="providerInfo || undefined" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />
    <GitLabAuthModal v-else-if="providerId === 'gitlab'" :is-open="showOAuthModal" :provider-info="providerInfo || undefined" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />
    <OAuthModal v-else :is-open="showOAuthModal" :provider="providerId" :provider-info="providerInfo || undefined" :reconnect-connection-id="reconnectConnectionId || undefined" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />

    <XiaomiMimoAuthModal :is-open="showXiaomiMimoModal" :on-success="handleOAuthSuccess" :on-close="() => (showXiaomiMimoModal = false)" @close="showXiaomiMimoModal = false" @update:is-open="(v) => (showXiaomiMimoModal = v)" />

    <IFlowCookieModal v-if="providerId === 'iflow'" :is-open="showIFlowCookieModal" :on-success="handleOAuthSuccess" :on-close="() => (showIFlowCookieModal = false)" @close="showIFlowCookieModal = false" @update:is-open="(v) => (showIFlowCookieModal = v)" />

    <AddApiKeyModal
      :is-open="showAddApiKeyModal"
      :provider="providerId"
      :provider-name="providerInfo.name"
      :is-compatible="isCompatible"
      :is-anthropic="isAnthropicCompatible"
      :auth-type="providerInfo.authType"
      :auth-hint="providerInfo.authHint"
      :website="providerInfo.website"
      :proxy-pools="proxyPools"
      :error="addConnectionError"
      :existing-names="connections.map((c) => c.name).filter(Boolean)"
      :on-save="handleSaveApiKey"
      :on-bulk-done="fetchDetailConnections"
      :on-close="() => { addConnectionError = ''; showAddApiKeyModal = false; }"
    />

    <EditConnectionModal :is-open="showEditModal" :connection="selectedConnection" :proxy-pools="proxyPools" :on-save="handleUpdateConnectionPage" :on-close="() => (showEditModal = false)" :on-reconnect="supportsReconnect ? handleReconnect : undefined" @close="showEditModal = false" @update:is-open="(v) => (showEditModal = v)" />

    <EditCompatibleNodeModal
      v-if="isCompatible"
      :is-open="showEditNodeModal"
      :node="providerNode"
      :on-save="handleUpdateNodePage"
      :on-close="() => (showEditNodeModal = false)"
      :is-anthropic="isAnthropicCompatible"
    />

    <AddCustomModelModal
      v-if="!isCompatible"
      :is-open="showAddCustomModel"
      :provider-alias="providerStorageAlias"
      :provider-display-alias="providerDisplayAlias"
      :on-save="handleSaveCustomFromModal"
      :on-close="() => (showAddCustomModel = false)"
    />

    <BulkImportCodexModal v-if="providerId === 'codex'" :is-open="showBulkImportCodex" :on-close="() => (showBulkImportCodex = false)" :on-success="fetchDetailConnections" />
    <BulkImportGrokCliModal v-if="providerId === 'grok-cli'" :is-open="showBulkImportGrokCli" :on-close="() => (showBulkImportGrokCli = false)" :on-success="fetchDetailConnections" />

    <AutoPingScheduleModal
      v-if="scheduleConnection"
      :is-open="!!scheduleConnection"
      :on-close="() => (scheduleConnection = null)"
      :connection="scheduleConnection"
      :reactive="autoPing.connections[scheduleConnection.id] === true"
      :schedule="autoPing.schedules?.[scheduleConnection.id] || null"
      :on-save="(result) => handleSaveAutoPing(scheduleConnection.id, result)"
    />

    <ConfirmModal
      :is-open="showAgRiskModal"
      title="Risk Notice"
      :message="previewById[providerId]?.deprecationNotice || 'This provider carries a security risk. Continue at your own discretion.'"
      confirm-text="I Understand, Continue"
      cancel-text="Cancel"
      variant="danger"
      @close="showAgRiskModal = false"
      @confirm="handleAgRiskConfirm"
    />

    <ConfirmModal
      :is-open="!!confirmState"
      :title="confirmState?.title || 'Confirm'"
      :message="confirmState?.message"
      variant="danger"
      @close="confirmState = null"
      @confirm="confirmState?.onConfirm?.()"
    />

  </div>
</template>

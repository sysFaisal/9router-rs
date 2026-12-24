<div align="center">

<img src="./images/9router.png?1" alt="9router-rs dashboard" width="800"/>

# 9router-rs

**Free AI Router & Token Saver — Rust + Vue edition**

Never stop coding. One OpenAI-compatible endpoint, 40+ providers,
automatic fallback, and 20–40% token savings on every request.

[![Rust](https://img.shields.io/badge/Rust-Axum%20%7C%20Tokio-dea584?logo=rust&logoColor=white)](#)
[![Vue](https://img.shields.io/badge/Vue-3-4fc08d?logo=vue.js&logoColor=white)](#)
[![Port](https://img.shields.io/badge/port-20228-blue)](#)
[![License](https://img.shields.io/badge/license-MIT-green)](./LICENSE)

[Quick Start](#-quick-start) • [Features](#-features) • [Architecture](./docs/ARCHITECTURE.md) • [Docker](./DOCKER.md)

</div>

---

## Why 9router-rs?

Stop wasting money, tokens, and hitting limits:

- ❌ Subscription quota expires unused every month
- ❌ Rate limits stop you mid-coding
- ❌ Tool outputs (`git diff`, `grep`, `ls`, …) burn tokens fast
- ❌ Expensive APIs ($20–50/month per provider)
- ❌ Manual switching between providers

**9router-rs solves this:**

- ✅ **RTK Token Saver** — auto-compress `tool_result` content, save 20–40% tokens per request
- ✅ **Maximize subscriptions** — track quota, use every bit before it resets
- ✅ **Auto fallback** — subscription → cheap → free, zero downtime
- ✅ **Multi-account** — round-robin between accounts per provider
- ✅ **Universal** — works with Claude Code, Codex, Cursor, Cline, any CLI tool

> **About the name:** 9router-rs is an **unofficial fork** of
> [9Router](https://github.com/decolua/9router) (originally Next.js + JavaScript),
> ported 1:1 to Rust + Vue. It is not affiliated with or endorsed by the
> upstream project, and support/issues belong here, not upstream.
> Logic, file names, DB schema, and JSON formats are preserved 1:1;
> only the language changed. It uses its own data dir (`~/.9router-rs`) and does
> **not** read `~/.9router` automatically — point `DATA_DIR` at an old
> 9Router data folder to reuse its database.

---

## How It Works

```text
┌─────────────┐
│  Your CLI   │  Claude Code · Codex · Cursor · Cline · OpenCode …
│   Tool      │
└──────┬──────┘
       │ http://localhost:20228/v1
       ↓
┌──────────────────────────────────────────────┐
│           9router-rs (Rust + Axum)           │
│  • RTK Token Saver                           │
│  • Format translation (OpenAI ↔ Claude …)    │
│  • Combo + account fallback                  │
│  • Quota tracking · auto token refresh       │
└──────┬───────────────────────────────────────┘
       │
       ├─→ [Tier 1 · SUBSCRIPTION] Claude Code, Codex, GitHub Copilot
       │      quota exhausted ↓
       ├─→ [Tier 2 · CHEAP]        GLM, MiniMax, Kimi
       │      budget limit ↓
       └─→ [Tier 3 · FREE]         Kiro, OpenCode Free, Vertex AI
```

Result: never stop coding, minimal cost, 20–40% token savings via RTK.

The Vue dashboard is served by the same binary from `vue-dist/` on disk, so a
release ships the executable plus the `vue-dist/` folder.

---

## ⚡ Quick Start

**Requires:** Rust, Node.js + npm (frontend build only), Git.

```bash
git clone https://github.com/sysFaisal/9router-rs.git
cd 9router-rs

cp .env.example .env        # set JWT_SECRET and INITIAL_PASSWORD

npm install                 # frontend deps (dev/build only)
npm run build               # Vue → vue-dist/
cargo build --release       # target/release/9router-rs (ship vue-dist/ beside it)
./target/release/9router-rs # port 20228
```

Open the dashboard at <http://localhost:20228>, connect a provider
(e.g. **Kiro AI** or **OpenCode Free** — both free), copy your API key
from Dashboard → Keys, then point your CLI tool at:

```text
Endpoint : http://localhost:20228/v1
API Key  : <key from dashboard>
Model    : kr/claude-sonnet-4.5
```

**Development mode** (frontend and backend separately):

```bash
npm run dev    # Vite on http://localhost:5173 (proxies /api + /v1 → 20228)
cargo run      # Axum backend on 20228
```

**Docker** (multi-stage: Node builds Vue → Rust builds binary → Debian slim):

```bash
docker build -t 9router-rs .
docker run -d --name 9router-rs -p 20228:20228 \
  -v 9router-rs-data:/app/data -e DATA_DIR=/app/data 9router-rs
```

…or `docker compose up -d --build` (includes an optional Headroom sidecar).
Details: [DOCKER.md](./DOCKER.md).

---

## 💡 Features

| Feature | What it does |
|---|---|
| 🚀 **RTK Token Saver** | Compresses tool outputs (`git status`, `find`, `ls`, `tree`, logs) before sending to the LLM. Fail-open: on any error the original request is forwarded untouched. |
| 🧠 **Headroom Token Saver** *(optional)* | External `/v1/compress` proxy called before routing. Enable in Dashboard → Endpoint → Token Saver. |
| 🪨 **Caveman Mode** | Injects a terse prompt so replies stay short. Up to ~65% fewer output tokens. |
| 🐴 **Ponytail Mode** | Injects a “lazy senior dev” prompt: minimal, YAGNI-first code. Stacks with Caveman + RTK. |
| 🎯 **3-Tier Fallback** | Subscription → cheap → free, automatically, per combo. |
| 📊 **Quota & Usage Tracking** | Live token counts, cost estimates, reset countdowns per provider/model. |
| 🔄 **Format Translation** | OpenAI ↔ Claude ↔ Gemini ↔ Responses ↔ Kiro ↔ Cursor ↔ … one gateway for every tool. |
| 👥 **Multi-Account** | Many accounts per provider, round-robin/priority routing with fallback. |
| 🔄 **Auto Token Refresh** | OAuth tokens refresh before expiry and on upstream 401/403. |
| 🎨 **Custom Combos** | Unlimited named model combinations with ordered fallback. |
| 💾 **Cloud Sync** *(optional)* | Sync providers, combos, and settings across devices. |
| 📝 **Request Logging** | Debug logs for troubleshooting. |

Bypass all token savers for a single request with header
`X-9Router-Token-Saver: off`.

<details>
<summary><b>RTK Token Saver in detail</b></summary>

Tool outputs (`git diff`, `grep`, `find`, `ls`, `tree`, log dumps…) often eat
30–50% of your prompt budget. RTK detects them and applies lossless
compression **before** the request reaches the LLM:

- **Filters:** `git-status`, `find`, `ls`, `tree`, `dedup-log`, `search-list`, `build-output`, `pytest`, `go-test`
- **Auto-detect:** inspects the first 1 KB of each `tool_result` — no config needed
- **Safe by design:** if a filter fails or makes output bigger, the original text is kept; errors never break your request
- **Universal:** runs before any format translation, so all formats benefit
- **Default ON:** toggle in Dashboard → Endpoint settings

```text
Without RTK: 47K tokens sent to LLM
With RTK:    28K tokens sent to LLM   (40% saved · same context · same answer)
```

</details>

<details>
<summary><b>Smart 3-tier fallback</b></summary>

Create a combo under Dashboard → Combos and name it for your CLI tool:

```text
Combo: "my-coding-stack"
  1. cc/claude-opus-4-6     (your subscription)
  2. glm/glm-4.7            (cheap backup)
  3. kr/MiniMax-M2.5        (free fallback)

→ switches automatically when quota runs out or errors occur
```

Account fallback runs first (next account of the same provider), then the
next model in the combo. Cooldowns use status-code + error-message heuristics.

</details>

---

## 🌐 Providers

- **OAuth:** Claude Code, Codex, GitHub Copilot, Kiro, Cursor, Antigravity, Kimchi, and more
- **API key (40+):** OpenAI, Anthropic, OpenRouter, GLM, Kimi, MiniMax, Gemini, DeepSeek, Groq, xAI, Mistral, Perplexity, Together, Fireworks, Cerebras, Cohere, NVIDIA, SiliconFlow, Nebius, Chutes, Hyperbolic, and custom OpenAI/Anthropic-compatible endpoints
- **Free:** Kiro AI (~50 credits/month), OpenCode Free (no auth), Vertex AI ($300 GCP credits for new accounts — use the Vertex AI Studio endpoint)
- **Self-hosted:** your own OpenAI-compatible STT / TTS / embedding servers (whisper.cpp, faster-whisper, Kokoro-FastAPI, llama.cpp, vLLM, Infinity, …) — address read from `providerSpecificData.baseUrl` per connection

Full registry: [`open-sse/providers/registry/`](./open-sse/providers/registry/).

---

## 💰 Pricing at a Glance

| Tier | Provider | Cost | Best for |
|---|---|---|---|
| 🚀 Token saver | RTK (built-in) | **Free** | Save 20–40% tokens on **every** request |
| 💳 Subscription | Claude Code, Codex, Copilot, Cursor | $10–200/mo | Already subscribed — maximize quota value |
| 💰 Cheap | GLM, MiniMax, Kimi | from $0.2/1M tokens | Budget backup |
| 🆓 Free | Kiro, OpenCode Free, Vertex | $0 within free tier | Zero-cost coding |

> **Costs explained:** the numbers in the dashboard are *estimates* for
> tracking and comparison — 9router-rs itself never charges anything.
> You only pay providers directly (subscriptions or API usage).
> If the dashboard shows “$290” while you use Kiro's free tier, that $290 is
> what you would have paid via paid APIs — your actual cost is $0.

---

## ⚙️ Configuration

All variables are documented in [.env.example](./.env.example). The essentials:

| Variable | Default | Notes |
|---|---|---|
| `JWT_SECRET` | *(required)* | Dashboard session cookie secret. **Never use the sample value in production.** |
| `INITIAL_PASSWORD` | `123456` (upstream default) | First-login password. **Must be overridden.** |
| `DATA_DIR` | `~/.9router-rs` | Database + runtime files. SQLite at `$DATA_DIR/db/data.sqlite`. |
| `PORT` | `20228` | Server port. |
| `HOSTNAME` | all interfaces | Bind host (Docker: `0.0.0.0`). |
| `API_KEY_SECRET`, `MACHINE_ID_SALT` | — | Hashing secrets for local API keys / machine id. |
| `BASE_URL`, `CLOUD_URL` | `http://localhost:20228`, `https://9router.com` | Cloud sync endpoints (server-side). |

**Database:** SQLite via SQLx, schema v5, 11 tables (`_meta`, `settings`,
`providerConnections`, `providerNodes`, `proxyPools`, `apiKeys`, `combos`,
`kv`, `usageHistory`, `usageDaily`, `requestDetails`). Schema and JSON formats
(`providerConnections.data`, …) are preserved 1:1 from 9Router, so an old
database file works when `DATA_DIR` points at the old data folder.

---

## 📖 Documentation

| Document | Contents |
|---|---|
| [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md) | System overview: request lifecycle, fallback, OAuth, cloud sync, data model |
| [TECH_STACK.md](./TECH_STACK.md) | Fixed stack choices and 1:1 porting rules |
| [PLAN.md](./PLAN.md) | Development plan and “database must stay identical” rules |
| [CLAUDE.md](./CLAUDE.md) | Short guide for AI agents / contributors |
| [open-sse/AGENTS.md](./open-sse/AGENTS.md) | Routing/translator engine conventions; how to add a provider |
| [DOCKER.md](./DOCKER.md) | Run and publish the Docker image |
| [CHANGELOG.md](./CHANGELOG.md) | Version history |

---

## 📄 License

MIT — see [LICENSE](./LICENSE).

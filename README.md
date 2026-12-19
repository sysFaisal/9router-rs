# 9router-rs

AI gateway lokal dengan satu endpoint OpenAI-compatible (`http://localhost:20228/v1`).
Satu API key untuk banyak provider, dengan fallback otomatis antar model dan antar akun,
hemat token lewat RTK, dan dashboard untuk mengatur semuanya.

9router-rs adalah port Rust + Vue dari [9Router](https://github.com/decolua/9router)
(Next.js + JavaScript). Logika, nama file, skema database, dan format JSON dipertahankan
1:1 dari asalnya; yang berubah hanya bahasa pemrogramannya. 9router-rs memakai data dir
sendiri (`~/.9router-rs` secara default) dan **tidak** membaca `~/.9router` secara otomatis —
untuk memindahkan data lama, arahkan `DATA_DIR` ke folder data 9Router Anda.

## Cara kerja

```
CLI / IDE (Claude Code, Codex, Cursor, Cline, ...)
   │  http://localhost:20228/v1      (OpenAI-compatible)
   ▼
9router-rs (Rust + Axum)
   ├─ RTK token saver   kompresi tool_result sebelum diteruskan
   ├─ translator        OpenAI ↔ Claude ↔ Gemini ↔ provider lain
   ├─ executor          panggilan upstream per provider
   ├─ combo fallback    model 1 gagal → model 2 → model 3
   └─ account fallback  akun 1 gagal → akun 2 (per provider)
   │
   ├─→ Provider OAuth      Claude Code, Codex, GitHub, Kiro, Cursor, ...
   ├─→ Provider API key    OpenAI, GLM, MiniMax, OpenRouter, ...
   └─→ Provider gratis     Kiro, OpenCode Free, Vertex AI
```

Dashboard Vue disajikan oleh binary yang sama lewat `rust-embed`
(folder `vue-dist/` ditanam ke dalam binary saat build release).

## Fitur utama

| Fitur | Keterangan |
|---|---|
| RTK Token Saver | Kompresi otomatis output tool (`git status`, `find`, `ls`, `tree`, log) sebelum dikirim ke LLM. Hemat 20–40% token input. Fail-open: kalau gagal, request asli diteruskan apa adanya. |
| Headroom Token Saver (opsional) | Proxy eksternal `/v1/compress` yang dipanggil sebelum routing. Diaktifkan dari Dashboard → Endpoint → Token Saver. |
| Caveman / Ponytail | Mode prompt ringkas (output hemat) dan mode kode minimal (YAGNI). Diaktifkan dari Dashboard → Endpoint. |
| Combo fallback | Satu nama combo berisi daftar model. Gagal di model pertama, otomatis lanjut ke berikutnya. |
| Multi-account | Banyak akun per provider, round-robin / prioritas, fallback antar akun. |
| Auto token refresh | Token OAuth diperbarui otomatis sebelum kedaluwarsa dan saat upstream membalas 401/403. |
| Format translation | OpenAI, Claude, Gemini, OpenAI Responses, Kiro, Cursor, dan format provider lain diterjemahkan dua arah. |
| Quota & usage tracking | Token, estimasi biaya, dan countdown reset kuota per provider/model. |
| Cloud sync (opsional) | Sinkronisasi provider, combo, dan settings antar perangkat. |
| Request logging | Debug log request/response untuk troubleshooting. |

Bypass semua token saver untuk satu request: header `X-9Router-Token-Saver: off`.

## Quick start

Butuh Rust (untuk backend), Node.js + npm (untuk build frontend Vue), dan Git.

```bash
git clone https://github.com/sysFaisal/9router-rs.git
cd 9router-rs
cp .env.example .env        # ganti JWT_SECRET dan INITIAL_PASSWORD

npm install                 # dependency frontend Vue (dev saja)
npm run build               # build Vue → vue-dist/
cargo build --release       # binary target/release/9router-rs (Vue ter-embed)
./target/release/9router-rs      # port 20228
```

Buka dashboard: <http://localhost:20228>

Mode pengembangan (frontend dan backend jalan terpisah):

```bash
npm install
npm run dev                 # Vite di http://localhost:5173, proxy /api + /v1 ke 20228
cargo run                   # backend Axum di port 20228
```

Lalu hubungkan satu provider dari dashboard (misalnya **Kiro AI** atau
**OpenCode Free** — keduanya gratis), salin API key dari Dashboard → Keys,
dan arahkan CLI tool Anda ke:

```
Endpoint : http://localhost:20228/v1
API Key  : <key dari dashboard>
Model    : kr/claude-sonnet-4.5
```

## Docker

Butuh Docker. Cara termudah dari source:

```bash
docker build -t 9router-rs .
docker run -d --name 9router-rs -p 20228:20228 \
  -v 9router-rs-data:/app/data -e DATA_DIR=/app/data 9router-rs
```

Atau pakai compose yang sudah ada (termasuk sidecar Headroom):

```bash
cp .env.example .env        # sesuaikan isinya
docker compose up -d --build
```

Data tersimpan di volume `9router-rs-data` (di container: `/app/data/db/data.sqlite`).
Detail: [DOCKER.md](./DOCKER.md).

## CLI launcher

Folder [`cli/`](./cli) berisi binary launcher Rust (`9router-rs`) yang mencari binary
server, meneruskan `--port`/`--host`/`DATA_DIR`, menunggu HTTP siap, lalu membuka
dashboard. Tanpa subcommand, ia langsung menjalankan server.

```bash
cd cli
cargo build --release
./target/release/9router-rs           # jalankan server + buka browser
./target/release/9router-rs connect   # hubungkan CLI tool tanpa server lokal
```

## Konfigurasi

Semua variabel ada di [.env.example](./.env.example). Yang wajib diganti:

| Variabel | Default | Keterangan |
|---|---|---|
| `JWT_SECRET` | — (wajib diisi) | Secret cookie sesi dashboard. **Jangan pakai nilai contoh di production.** |
| `INITIAL_PASSWORD` | `123456` di kode asal | Password login pertama. **Wajib diganti.** |
| `DATA_DIR` | `~/.9router-rs` | Lokasi database dan file runtime. |
| `PORT` | `20228` | Port server. |
| `HOSTNAME` | — | Host bind (Docker: `0.0.0.0`). |

Database: SQLite via SQLx di `$DATA_DIR/db/data.sqlite`, schema version 2,
11 tabel (`settings`, `providerConnections`, `providerNodes`, `proxyPools`,
`apiKeys`, `combos`, `kv`, `usageHistory`, `usageDaily`, `requestDetails`, `_meta`).
Skema dan format JSON (`providerConnections.data`, dll.) dipertahankan persis dari
9Router asal, jadi file database lama terbaca bila `DATA_DIR` diarahkan ke folder
data 9Router tersebut. 9router-rs sendiri tidak membaca `~/.9router` secara otomatis.

## Provider

- **OAuth**: Claude Code, Codex, GitHub Copilot, Kiro, Cursor, Antigravity, Kimchi, dan lainnya.
- **API key**: OpenAI, Anthropic, OpenRouter, GLM, Kimi, MiniMax, Gemini, DeepSeek, Groq, xAI, Mistral, Perplexity, Together, Fireworks, Cerebras, Cohere, NVIDIA, SiliconFlow, dan 20+ lagi.
- **Gratis**: Kiro AI (~50 kredit/bulan), OpenCode Free (tanpa auth), Vertex AI ($300 kredit akun GCP baru — gunakan endpoint Vertex AI Studio).
- **Self-hosted**: STT/TTS/embedding OpenAI-compatible dari mesin sendiri (whisper.cpp, faster-whisper, Kokoro-FastAPI, llama.cpp, vLLM, dll). Alamat server dibaca dari `providerSpecificData.baseUrl` per koneksi.

Daftar lengkap ada di registry: `open-sse/providers/registry/`.

## Biaya

Software ini gratis dan tidak pernah menagih apa pun. Angka "cost" di dashboard
adalah estimasi untuk perbandingan saja — yang Anda bayar adalah provider langsung
(langganan atau API key provider). Provider gratis tetap gratis sesuai kuota
free tier masing-masing.

## Dokumentasi

| File | Isi |
|---|---|
| [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md) | Arsitektur singkat: request lifecycle, fallback, OAuth, cloud sync, data model. |
| [TECH_STACK.md](./TECH_STACK.md) | Pilihan stack yang tetap dan aturan porting 1:1. |
| [PLAN.md](./PLAN.md) | Rencana pengembangan + aturan database harus-sama. |
| [CLAUDE.md](./CLAUDE.md) | Panduan kerja untuk AI agent / kontributor kode. |
| [open-sse/AGENTS.md](./open-sse/AGENTS.md) | Konvensi engine routing/translator + cara menambah provider. |
| [DOCKER.md](./DOCKER.md) | Menjalankan di Docker dan publish image. |
| [CHANGELOG.md](./CHANGELOG.md) | Catatan perubahan versi. |

## Lisensi

MIT — lihat [LICENSE](./LICENSE).

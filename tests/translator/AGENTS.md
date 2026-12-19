# Test lapisan translasi

Test untuk `open-sse/translator/`. Tujuan: (1) coverage berbasis data untuk
setiap provider/model, (2) membuka bug akibat memakai OpenAI sebagai format antara.

> Catatan status: isi di bawah adalah peta struktur dan bug asal 9Router
> (`open-sse/translator/**/*.js` + suite vitest). Di 9router-rs file-nya Rust
> (`.rs`), dan test runner aktifnya `cargo test --test harness`
> (lihat `tests/README.md`). Pakai peta ini sebagai referensi pemetaan kasus,
> bukan sebagai perintah yang bisa langsung dijalankan.

## 1. Struktur lapisan translasi (`open-sse/translator/`)

Pipeline memakai **OpenAI sebagai format antara**:

- Request: `source -> openai -> target` (`translate_request`)
- Response (chunk SSE): `target -> openai -> source` (`translate_response`)
- Bila `source === target` -> translasi dilewati (passthrough).

Komponen:

- `index.rs` — `translate_request` / `translate_response` /
  `register(from, to, request_fn, response_fn)` / registry.
- `formats.rs` — enum `FORMATS` (openai, claude, gemini, gemini-cli,
  openai-responses, antigravity, kiro, cursor, commandcode, ollama, vertex).
- `request/<from>-to-<to>.rs` — translasi request satu arah.
- `response/<from>-to-<to>.rs` — translasi response SSE satu arah.
- `schema/` — enum data murni (tanpa logika): `roles.rs` (ROLE, GEMINI_ROLE),
  `blocks.rs` (OPENAI_BLOCK, CLAUDE_BLOCK, RESPONSES_ITEM, daftar tipe valid),
  `finishReasons.rs` (OPENAI_FINISH, CLAUDE_STOP, GEMINI_FINISH),
  `defaults.rs` (MODEL_FALLBACK, DEFAULT_IMAGE_MIME).
- `concerns/` — LOGIKA translasi lintas format: `chunk.rs`, `usage.rs`,
  `reasoning.rs`, `thinking.rs` (effort<->budget/level), `toolCall.rs`,
  `finishReason.rs` (fungsi mapping), `image.rs`, `json.rs`.
- `formats/` — logika per format: `openai.rs` (filter_to_openai_format),
  `claude.rs`, `gemini.rs`, `responsesApi.rs`, `maxTokens.rs`.

**Jebakan jembatan OpenAI** (sumber sebagian besar bug): lewat OpenAI dengan
mudah menghilangkan `thinking`/`reasoning`, URL gambar (non-base64),
`input_audio`, `is_error`; `id`/`index` tool menjadi tidak stabil (parallel
tool calls), system block non-teks, `tool_choice:"none"`.

## 2. Layout test asal

| File | Peran |
|---|---|
| `matrix.js` | Baca `PROVIDER_MODELS` -> bangun matriks (alias, model, targetFormat, strip, upstreamId). Inti DRY. |
| `registerAll.js` | Impor setiap translator agar efek samping `register()` jalan. **Wajib** (lihat §5). |
| `coverage-all-models.test.js` | Tier 1: setiap model diterjemahkan tanpa throw; strip diterapkan benar. |
| `format-roundtrip.test.js` | Tier 2: tool id/system/parallel bertahan melewati jembatan. |
| `bugs-openai-bridge.test.js` | Membuka bug konkret (dengan file:line sumber). |

Di 9router-rs, kasus-kasus ini dipetakan ke fixture + assertion di
`tests/harness/translator.rs`; yang perilakunya belum terhubung ditandai `#[ignore]`.

## 3. Menjalankan

Aktif di 9router-rs:

```bash
cargo test --test harness
```

Perintah asal (untuk referensi pemetaan upstream, **bukan** cara menjalankan di repo ini):

```bash
npx vitest run --config tests/vitest.config.js "tests/translator/"
RUN_REAL=1 npx vitest run --config tests/vitest.config.js "tests/translator/real/"
```

Test `real/` asal memanggil provider live memakai kredensial dari DB lokal.
Di 9router-rs jangan jalankan panggilan live tanpa kredensial eksplisit; perlakukan
error akun/kuota (401/402/403/429) sebagai isu kredensial, bukan kegagalan test.

## 4. Provider baru -> test ter-cover otomatis (asal)

Di asal: tambah key ke `PROVIDER_MODELS` (`open-sse/config/providerModels.js`)
plus config di `open-sse/config/providers.js` -> `coverage-all-models.test.js`
jalan otomatis untuk model baru tanpa edit test; `matrix.js` membaca config langsung.

Di 9router-rs: ikuti pola yang sama di data registry Rust — tambah definisi provider
di `open-sse/providers/registry/`, biarkan harness registry yang memeriksa invariant.
Hanya tambah test khusus bila provider punya format spesial yang tidak round-trip bersih (§7).

## 5. Kenapa `registerAll` wajib (asal)

Di asal `translator/index.js` memakai `require(...)` untuk lazy-load translator.
Di bawah vitest/ESM, `require` **diam-diam no-op** -> registry kosong ->
`translateRequest` melewati langkah translasi -> **false pass** (data hilang
tapi test hijau karena salah).

Di Rust padanannya: file translator baru wajib didaftarkan di
`open-sse/translator/index.rs`, kalau tidak tidak akan pernah jalan (§ konvensi di `open-sse/AGENTS.md`).

## 6. Konvensi bug-exposure — `it.fails` (asal)

- Bug terkonfirmasi di app tapi belum diperbaiki -> pakai `it.fails(...)`.
- `it.fails` **lulus selama app masih punya bug**, **jadi merah begitu bug diperbaiki**
  -> pengingat untuk memperbarui test (ganti `it.fails` -> `it` dan konfirmasi perilaku benar).
- Pola test bug baru: input asli -> assert perilaku "seharusnya dipertahankan"
  -> bungkus `it.fails` + komentar `file:line` sumber.

Di Rust: padanannya test `#[ignore]` dengan alasan + pemetaan kasus upstream
(lihat `tests/harness/README.md`). Bug yang sudah diperbaiki -> lepas ignore dan kunci dengan assertion upstream.

## 7. Format spesial yang perlu diawasi

- `kiro` (AWS EventStream biner), `cursor` (protobuf ConnectRPC), `commandcode`
  (NDJSON) -> response **tidak** round-trip bersih lewat openai; test lewat
  executor providernya, bukan hanya translator.
- Satu provider dua format (paling rapuh): `opencode-go` (model minimax ->
  claude, lain openai), `github` (eskalasi `/chat/completions` -> `/responses`
  saat runtime), `xiaomi-tokenplan` (alias claude).
- `gemini`/`gemini-cli`: hanya pesan system **terakhir** yang dipertahankan ->
  pesan system sebelumnya hilang.

## 8. Bug yang diketahui (daftar asal, rujukan `file:line` JS)

Dicatat apa adanya dari suite asal; baris mengacu file `.js` upstream.
Di 9router-rs, periksa file `.rs` padanannya sebelum menyimpulkan.

**Claude (`bugs-claude-to-openai`)**

| Bug | Sumber asal |
|---|---|
| Gambar Claude `source.type="url"` dibuang (hanya base64) | `request/claude-to-openai.js:133-141` |
| Blok gambar `tool_result` -> JSON mentah | `request/claude-to-openai.js:155-173` |
| `tool_result.is_error` hilang | `request/claude-to-openai.js:155-173` |
| `thinking`/`redacted_thinking` dibuang via jembatan | `request/claude-to-openai.js:128` |

**OpenAI -> Claude**

| Bug | Sumber asal |
|---|---|
| Selalu injeksi system prompt "You are Claude Code" | `request/openai-to-claude.js:124-134` |
| `reasoning_content` tidak dipetakan ke thinking block | `request/openai-to-claude.js:268-273` |
| `tool_choice:"none"` -> `auto` | `request/openai-to-claude.js:298` |
| `input_audio` dibuang | `request/openai-to-claude.js` (tidak ada branch audio) |

**Codex Responses**

| Bug | Sumber asal |
|---|---|
| function_call nama kosong bisa tinggalkan `tool_calls: []` | `request/openai-responses.js:103` |
| `arguments` tidak dikoersi ke string | `request/openai-responses.js:109-110` |
| `input_image` memakai `file_id` sebagai url mentah | `request/openai-responses.js:75-77` |

**Antigravity**

| Bug | Sumber asal |
|---|---|
| functionResponse + functionCall di konten sama -> tool calls dibuang | `request/antigravity-to-openai.js:177-189` |
| functionCall tanpa id -> id acak tidak stabil | `request/antigravity-to-openai.js:167` |

**Kiro**

| Bug | Sumber asal |
|---|---|
| `JSON.parse(arguments)` throw pada JSON buruk (tanpa try/catch) | `request/openai-to-kiro.js:214-216` |
| `max_tokens` hardcode 32000 | `request/openai-to-kiro.js:309` |
| Gambar remote -> teks `[Image: url]` | `request/openai-to-kiro.js:132-134` |

**Gemini / Cursor / CommandCode**

| Bug | Sumber asal |
|---|---|
| Hanya pesan system terakhir dipertahankan | `request/openai-to-gemini.js:92-96` |
| Cursor membuang konten gambar | `request/openai-to-cursor.js:12-24` |
| Cursor `max_tokens` hardcode 32000 | `request/openai-to-cursor.js:179` |
| CommandCode args JSON buruk -> `{}` diam-diam | `request/openai-to-commandcode.js:53-57` |
| CommandCode gambar -> `[image omitted]` | `request/openai-to-commandcode.js:41-42` |

Memperbaiki bug -> jalankan harness; test `#[ignore]` yang cocok diperbarui
jadi assertion biasa dan diverifikasi perilakunya.

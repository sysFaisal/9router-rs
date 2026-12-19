# open-sse (Rust)

Engine SSE provider-agnostic: satu request bergaya OpenAI -> provider mana pun
(chat LLM, gambar, embedding, TTS, STT, search), di-stream balik dalam format klien.
Semua file di folder ini sekarang Rust (`.rs`); nama file mengikuti file `.js`
9Router asal.

## Request lifecycle (chat)

`handlers/chatCore.rs` -> `services/model.rs` `parse_model` (resolve `provider/model`)
-> **RTK khusus `cursor`** (`rtk/` mengompresi `tool_result`/`role:tool` format sumber
in-place — translator cursor menulis ulang bentuk itu, jadi provider ini wajib **sebelum**
translate) -> `translator/index.rs` `translate_request` (format klien -> format provider)
-> **savers sesudah translate** (`rtk/` untuk provider lain, `rtk/headroom.rs` proxy kompresi
eksternal, `rtk/caveman.rs`/`rtk/ponytail.rs` injeksi system prompt — semuanya fail-open)
-> `executors/index.rs` `get_executor(provider)` -> `executor.execute()` (stream upstream)
-> `translate_response` (chunk provider -> format klien) -> SSE keluar.

## Peta folder

- `config/` — **semua** konstanta/config (jangan hardcode di tempat lain).
  `providers.rs`/`registry/` (definisi provider), `providerModels.rs` asal
  (matriks alias->model), `runtimeConfig.rs` (timeout, limit token), `*Constants.rs`.
- `translator/` — konversi format. `request/<from>-to-<to>.rs`, `response/<from>-to-<to>.rs`,
  `schema/` (enum: ROLE, CLAUDE_BLOCK...), `concerns/` (logika bersama),
  `formats.rs`+`formats/` (per format). Entry/registry: `index.rs`.
- `executors/` — panggilan upstream per provider. `base.rs` (BaseExecutor),
  satu file per provider khusus, `index.rs` peta. `default.rs` menangani
  provider OpenAI-compatible.
- `providers/` — bangun registry + `capabilities.rs` + `pricing.rs`. Entry: `index.rs` (PROVIDERS).
- `handlers/` — inti per modalitas (chat/image/embedding/tts/stt/search) + sub-folder provider.
  `chatCore/` berisi handler streaming/non-streaming/sse-to-json.
- `rtk/` — pembunuh token request. `index.rs` mengompresi konten `tool_result` in-place
  (bentuk OpenAI/Claude/Kiro); `filters/` kompresor per tool + `autodetect.rs`;
  `headroom.rs` proxy kompresi eksternal; `caveman.rs` injektor prompt sistem.
- `transformer/` — `responsesTransformer.rs` (Chat Completions SSE -> Codex Responses API SSE),
  `streamToJsonConverter.rs`.
- `shared/` — auth/identitas lintas provider: `clineAuth.rs`, `machineId.rs`, `qoder/`.
- `services/` — `model.rs`, `provider.rs`, `accountFallback.rs`, `combo.rs`, `compact.rs`,
  `tokenRefresh/`+`tokenRefresh.rs`, `oauthCredentialManager.rs`, `usage/`,
  `projectId.rs`, `kiroModels.rs`/`qoderModels.rs`.
- `utils/` — streamHandler, stream, sse, error, sessionManager, claudeCloaking,
  clientDetector, proxyFetch, cursorProtobuf/cursorChecksum, ollamaTransform.

## Konvensi

- Config-driven, DRY. **Jangan pernah hardcode** nilai, model, atau string block/role —
  pakai konstanta `config/` + `schema/`. (Nama field Rust snake_case; nama key JSON
  dan kolom DB tetap persis asal — camelCase.)
- Pipeline translator pivot lewat OpenAI sebagai format antara. Translator yang
  terdaftar pada pasangan `source:target` persis (mis. `claude:kiro`) berjalan
  sebagai **direct route**, melewati double-hop yang lossy.
- Translator self-register lewat `register(from, to, reqFn, resFn)` sebagai efek
  samping deklarasi modul — file baru **wajib** didaftarkan di `translator/index.rs`.

## Cara menambah

- **Provider**: salin `providers/REGISTRY_TEMPLATE.js` asal -> `providers/registry/{id}.rs`;
  tambahkan model ke data model asal (`config/providerModels`). Provider generik
  tidak butuh executor (DefaultExecutor menangani API OpenAI-compatible).
  `registry/index.rs` hasil generate — regenerate, jangan edit manual; template dikecualikan.
- **Executor** (hanya untuk upstream non-standar): subclass `BaseExecutor`
  (override `get_base_urls`/`build_headers`/`build_url`/`execute`), daftarkan di
  peta `executors/index.rs`. `get_executor` fallback ke `DefaultExecutor` bila tidak ada.
- **Translator**: tambah `request|response/<from>-to-<to>.rs` yang memanggil
  `register(...)`, lalu daftarkan di `translator/index.rs`. Pakai ulang
  `schema/` + `concerns/` — jangan implementasi ulang parsingnya.

## Jebakan

- Jembatan OpenAI itu lossy (thinking, gambar non-base64, tool id, `is_error`) —
  utamakan direct route untuk pasangan rapuh.
- Format biner/protobuf khusus (kiro EventStream, cursor protobuf, commandcode NDJSON)
  tidak round-trip lewat OpenAI — tangani di executor providernya.
- `rtk/` + `headroom.rs` memutasi body request in-place dan **fail-open**: error apa pun
  mengembalikan null dan body dibiarkan utuh — jangan pernah throw keluar dari sana.
  RTK melewati hasil `tool_result` berstatus error untuk menjaga jejak error.

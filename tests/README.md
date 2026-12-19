# Test 9router-rs

Test Rust untuk port ini. Entry point yang didukung:

```bash
cargo test --test harness
```

`tests/harness.rs` adalah root crate test integrasi tunggal. Ia mendeklarasikan
submodulnya dengan `#[path]`:

- `tests/harness/registry.rs` — invariant registry provider (id unik, alias unik
  bila ada, model statis non-kosong untuk provider `llm`).
  Ditulis ulang dari `tests/__baseline__/verify-providers.mjs` + `verify-alias.mjs`
  9Router asal; data di `tests/harness/fixtures/registry.json`.
- `tests/harness/translator.rs` — kontrak fixture request/response dari
  `tests/translator/*.test.js` asal (`format-roundtrip`, `bugs-kiro`,
  `bugs-codexCli-responses`, `bugs-3905-deepseek-tool-type`, `golden-request`).
  Test perilaku yang belum ada panduannya ditandai `#[ignore]` dengan alasan.

Detail, baseline, dan daftar ignore: `tests/harness/README.md`.

## Yang belum terhubung

Semua lain di bawah `tests/` adalah mirror 1:1 dari `tests/` 9Router asal
(`unit/**` ~484 file `.rs`, `translator/**`, `auth/**`, `__baseline__/*.rs`,
`vitest.config.rs`): stub `ponytail:` berisi satu `module_name()`. Belum
dikonversi dan bukan target test — dikonversi satu per satu ke harness;
stub yang belum dikonversi tetap di tempatnya.

`autotests = false` di `Cargo.toml` root mencegah stub mirror itu menjadi
target test. `cargo test` polos menjalankan unit test binary + target `harness`.

## Baseline upstream

Suite 9Router asal: ~938 pass / ~64 fail dari 520 file `*.test.js`
(26 tercatat di `tests/__baseline__/known-fails.txt`, plus test cloud worker
yang mengimpor folder `cloud/` yang tidak ada di repo ini, test oauth xai yang
timeout, dan panggilan provider live `*.real.test.js`).
Harness Rust hanya mencakup subset registry + translator yang stabil —
targetnya bukan hijau penuh.

## Test yang di-ignore

Test perilaku translator di-`#[ignore]` karena `open-sse/translator/**` masih
sebagian stub. Setiap test ignore di `tests/harness/translator.rs` membawa
alasan dan kasus upstream yang dipetakannya. Bug upstream yang diketahui tetap
terlihat di sana, tidak disembunyikan: kiro `max_tokens` diabaikan (hardcode
32000) dan `image_url` remote diratakan jadi teks; Codex `tool_calls: []`
kosong dan `input_image` `file_id` dipakai sebagai URL mentah.

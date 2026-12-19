# Harness test 9router-rs

Harness test Rust untuk dua area perilaku paling stabil yang diport dari 9Router:
registry provider dan translator. Satu crate test integrasi:

- `tests/harness.rs` — root crate; mendeklarasikan submodul `registry` dan
  `translator` dengan `#[path]` (file di `tests/harness/` bukan target test terpisah).
- `tests/harness/registry.rs` — invariant registry (id/alias unik, model statis
  non-kosong untuk provider `llm`, tidak ada model id duplikat).
  Logika ditulis ulang dari `tests/__baseline__/verify-providers.mjs` +
  `verify-alias.mjs` 9Router, diterapkan ke `fixtures/registry.json`.
- `tests/harness/translator.rs` — test kontrak fixture atas body request yang
  diangkat dari `tests/translator/*.test.js` asal, plus test perilaku yang tetap
  `#[ignore]` sampai translator Rust terhubung penuh.
- `fixtures/registry.json` — id/alias/models/serviceKinds diekstrak dari registry
  provider asal. Regenerate dengan skrip generator fixture yang ada di folder ini.

## Menjalankan

```bash
cargo test --test harness
```

Hanya target itu yang didukung. `cargo test` polos juga mengompilasi binary dan
stub mirror `tests/**/*.test.rs` yang belum terhubung sebagai target test
(lihat `tests/README.md`).

## Baseline

Suite upstream 9Router: ~938 pass / ~64 fail dari 520 file `*.test.js`
(26 known-fails tercatat, plus test cloud-worker dan provider live yang tidak
bisa jalan di sini). Harness ini menargetkan subset stabil saja; bukan port
hijau-penuh dari suite upstream.

## Temuan data upstream (registry)

Diassert terhadap data upstream asli; tetap terlihat, tidak diam-diam diperbaiki:

- `mimo-free` mendeklarasikan alias `mmf` sedangkan provider hidden lain punya
  id `mmf` (keduanya `hidden: true` upstream, jadi routing tidak pernah
  menyelesaikannya). Test tabrakan hanya menandainya bila salah satu sisi terlihat.
- `gemini` mendeklarasikan sebagian model id dua kali (`gemini-2.5-pro` dst.) —
  sekali sebagai chat, sekali dengan `kind: "stt"`. Test duplikat mengunci
  pada `(id, kind)`.
- Dua entri model fixture punya `id: null`: grok-cli index 0
  (`id: GROK_CLI_MODEL`, konstanta non-literal yang tidak bisa diselesaikan
  extractor) dan codex index 35 (artefak extractor di akhir blok `models`
  codex.js). Keduanya dilewati test duplikat dengan alasan itu; tidak dibuat-buat.

## Ignore (perilaku translator)

Setiap test perilaku translator di-ignore dengan alasan tertulis, karena
sebagian `open-sse/translator/**` masih stub `ponytail:` — belum ada
`translateRequest` lengkap untuk dipanggil. Test ignore menyebut kasus upstream
yang dipetakannya; lepas ignore-nya bila translator Rust sudah terhubung, dan
ambil output harapan dari assertion vitest upstream (jangan karang sendiri).
Test `*_contract` yang lulus mengunci fixture itu sendiri (JSON valid, pasangan tool id).

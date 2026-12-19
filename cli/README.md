# 9router-rs CLI

Launcher Rust untuk server 9router-rs. Package `9router-rs-cli`, binary `9router-rs`.
Tanpa subcommand, launcher mencari binary server Rust `9router-rs`, meneruskan
`--port`/`--host` serta `DATA_DIR`, menunggu HTTP siap, lalu membuka dashboard
kecuali `--no-browser`. Subcommand `connect`, `show`, dan `xai video` jalan
tanpa server lokal.

## Build dan jalankan

Butuh Rust. Binary server (`9router-rs` dari root repo) harus sudah terbangun
dan bisa ditemukan launcher (di `PATH` atau satu folder dengan launcher).

```bash
cd cli
cargo build --release
./target/release/9router-rs                 # jalankan server + buka browser
./target/release/9router-rs --port 20228    # port eksplisit (default 20228)
./target/release/9router-rs --no-browser    # jangan buka browser
./target/release/9router-rs connect         # hubungkan CLI tool tanpa server lokal
./target/release/9router-rs show            # tampilkan info koneksi
```

Port default **20228**, data dir default **`~/.9router-rs`** — sama dengan server.
Launcher tidak membaca `~/.9router`; arahkan `DATA_DIR` bila perlu DB lama.

## Kontrak

- Server: `http://localhost:20228`, API OpenAI-compatible di `/v1`, dashboard di `/`.
- Data: `$DATA_DIR/db/data.sqlite` (SQLite), default `~/.9router-rs`.
- Env yang diteruskan ke server: `PORT`, `HOSTNAME` (dari `--host`), `DATA_DIR`, sisanya dari environment shell Anda.

## Catatan

Folder `cli/src/`, `cli/hooks/`, dan `cli/scripts/` berisi modul Rust launcher
(port 1:1 dari launcher JS 9Router asal). Jangan ubah kontrak port/env di atas
tanpa memeriksa `cli/src/cli/api/client.rs` dan `cli/cli.rs`.

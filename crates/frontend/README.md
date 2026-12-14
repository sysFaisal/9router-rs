# Frontend Leptos (Trunk)

Frontend dashboard 9Router berbasis Leptos 0.8 CSR + leptos_router 0.8, di-build dengan Trunk.

## Prasyarat

- Rust dengan target `wasm32-unknown-unknown`:

  ```sh
  rustup target add wasm32-unknown-unknown
  ```

- Node.js + npm (untuk `@tailwindcss/cli`, lihat di bawah).

## Install Trunk 0.22.2

Pilih salah satu:

Unduh biner release resmi dari GitHub (disarankan, cepat), misalnya untuk linux x86_64:

```sh
curl -fL -o /tmp/trunk-x86_64-unknown-linux-musl.tar.gz https://github.com/trunk-rs/trunk/releases/download/v0.22.2/trunk-x86_64-unknown-linux-musl.tar.gz
tar -xzf /tmp/trunk-x86_64-unknown-linux-musl.tar.gz -C /tmp
install -m 0755 /tmp/trunk ~/.local/bin/trunk
trunk --version   # trunk 0.22.2
```

Atau dari crates.io (compile dari source, lebih lama):

```sh
cargo install trunk --version 0.22.2
```

## Install dependensi JS

Dari root repo, install `node_modules` agar `@tailwindcss/cli` tersedia:

```sh
npm install
```

## Build

```sh
cd crates/frontend
trunk build
```

Hasil build berada di `crates/frontend/dist/`.

Untuk pengembangan dengan live-reload:

```sh
cd crates/frontend
trunk serve
```

## CSS

`build-css.sh` berjalan otomatis lewat hook `pre_build` di `Trunk.toml`: hook tersebut mengompilasi `src/assets/globals.css` (Tailwind v4) menjadi `crates/frontend/assets.css` (CSS polos hasil generate, ter-ignore git). Output itu kemudian di-copy oleh Trunk lewat `rel="css"` di `index.html`. File `assets.css` jangan diedit manual; ubah sumbernya di `src/assets/globals.css`.

## Menyajikan lewat backend

Backend (`cargo run` di root repo) menyajikan `crates/frontend/dist` bila `crates/frontend/dist/index.html` ada, dengan fallback ke `dist/index.html` (output `vite build` lama). Restart backend setelah build agar kandidat statis terbaru terbaca.

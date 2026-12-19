# 9router-rs

> 完全なドキュメントは [メイン README](../README.md)（インドネシア語）にあります。本ページは短い要約です。

9router-rs は [9Router](https://github.com/decolua/9router) の Rust + Vue 移植版です。
ローカル AI ゲートウェイで、OpenAI 互換エンドポイント1つ
（`http://localhost:20228/v1`）から40以上のアップストリームプロバイダへルーティングし、
モデル間・ アカウント間で自動フォールバックし、RTK でトークンを節約し、
すべてを管理する Vue ダッシュボードを備えます。

## クイックスタート

```bash
cp .env.example .env        # JWT_SECRET と INITIAL_PASSWORD を変更
npm install                 # フロントエンドビルド専用（Node）
npm run build               # Vue -> vue-dist/
cargo build --release       # Rust バイナリ（Vue 埋め込み）
./target/release/9router-rs      # ポート 20228
```

または Docker で：`docker build -t 9router-rs .` — [DOCKER.md](../DOCKER.md) を参照。

## 要点

- バックエンド：Rust + Axum。DB：SQLite（SQLx）、デフォルトのデータディレクトリは `~/.9router-rs`。
- フロントエンド：Vue 3 + Vite。ビルド結果は `rust-embed` でバイナリに埋め込み。
- アーキテクチャと開発情報：[docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) と [CLAUDE.md](../CLAUDE.md)。

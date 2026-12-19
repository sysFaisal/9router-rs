# 9router-rs

> Tài liệu đầy đủ nằm ở [README chính](../README.md) (bằng tiếng Indonesia). Trang này chỉ là tóm tắt ngắn.

9router-rs là bản port Rust + Vue của [9Router](https://github.com/decolua/9router):
một gateway AI cục bộ với một endpoint tương thích OpenAI duy nhất
(`http://localhost:20228/v1`), định tuyến tới hơn 40 nhà cung cấp upstream,
tự động chuyển dự phòng giữa các model và tài khoản, tiết kiệm token bằng RTK,
và một dashboard Vue để quản lý mọi thứ.

## Bắt đầu nhanh

```bash
cp .env.example .env        # đổi JWT_SECRET và INITIAL_PASSWORD
npm install                 # chỉ để build frontend (Node)
npm run build               # Vue -> vue-dist/
cargo build --release       # binary Rust (Vue được nhúng)
./target/release/9router-rs      # cổng 20228
```

Hoặc dùng Docker: `docker build -t 9router-rs .` — xem [DOCKER.md](../DOCKER.md).

## Tóm tắt

- Backend: Rust + Axum; DB: SQLite (SQLx), thư mục dữ liệu mặc định `~/.9router-rs`.
- Frontend: Vue 3 + Vite, kết quả build được nhúng vào binary qua `rust-embed`.
- Kiến trúc và phát triển: [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) và [CLAUDE.md](../CLAUDE.md).

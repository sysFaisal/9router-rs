# 9router-rs

> 完整说明请阅读主 [README](../README.md)（印尼语）。本页只作简要介绍。

9router-rs 是 [9Router](https://github.com/decolua/9router) 的 Rust + Vue 移植版：
本地 AI 网关，提供一个 OpenAI 兼容接口（`http://localhost:20228/v1`），
路由到 40 多个上游提供商，自动在模型和账号之间故障转移，
通过 RTK 节省 token，附带 Vue 仪表盘。

## 快速开始

```bash
cp .env.example .env        # 修改 JWT_SECRET 和 INITIAL_PASSWORD
npm install                 # 仅前端构建时需要 Node
npm run build               # 构建 Vue -> vue-dist/
cargo build --release       # Rust 二进制（含嵌入的 Vue 前端）
./target/release/9router-rs      # 端口 20228
```

也可以用 Docker：`docker build -t 9router-rs .`，详见 [DOCKER.md](../DOCKER.md)。

## 要点

- 后端：Rust + Axum；数据库：SQLite（SQLx），默认数据目录 `~/.9router-rs`。
- 前端：Vue 3 + Vite，结果通过 `rust-embed` 嵌入二进制。
- 架构、配置和开发说明见 [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) 与 [CLAUDE.md](../CLAUDE.md)。

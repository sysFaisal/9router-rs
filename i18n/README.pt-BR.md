# 9router-rs

> A documentação completa está no [README principal](../README.md) (em indonésio). Esta página é só um resumo curto.

O 9router-rs é um port em Rust + Vue do [9Router](https://github.com/decolua/9router):
um gateway de IA local com um único endpoint compatível com OpenAI
(`http://localhost:20228/v1`), roteamento para mais de 40 provedores upstream,
fallback automático entre modelos e contas, economia de tokens via RTK
e um painel Vue para gerenciar tudo.

## Início rápido

```bash
cp .env.example .env        # troque JWT_SECRET e INITIAL_PASSWORD
npm install                 # só para build do frontend (Node)
npm run build               # Vue -> vue-dist/
cargo build --release       # binário Rust (Vue embutido)
./target/release/9router-rs      # porta 20228
```

Ou via Docker: `docker build -t 9router-rs .` — veja [DOCKER.md](../DOCKER.md).

## Resumo

- Backend: Rust + Axum; banco: SQLite (SQLx), diretório de dados padrão `~/.9router-rs`.
- Frontend: Vue 3 + Vite, resultado embutido no binário via `rust-embed`.
- Arquitetura e desenvolvimento: [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) e [CLAUDE.md](../CLAUDE.md).

# 9router-rs

> La documentation complète est dans le [README principal](../README.md) (en indonésien). Cette page n’est qu’un court résumé.

9router-rs est un port Rust + Vue de [9Router](https://github.com/decolua/9router) :
une passerelle IA locale avec un seul endpoint compatible OpenAI
(`http://localhost:20228/v1`), un routage vers plus de 40 fournisseurs amont,
un basculement automatique entre modèles et comptes, une économie de tokens via RTK
et un tableau de bord Vue pour tout gérer.

## Démarrage rapide

```bash
cp .env.example .env        # remplacez JWT_SECRET et INITIAL_PASSWORD
npm install                 # uniquement pour le build du frontend (Node)
npm run build               # Vue -> vue-dist/
cargo build --release       # binaire Rust (Vue embarqué)
./target/release/9router-rs      # port 20228
```

Ou avec Docker : `docker build -t 9router-rs .` — voir [DOCKER.md](../DOCKER.md).

## En bref

- Backend : Rust + Axum ; BD : SQLite (SQLx), dossier de données par défaut `~/.9router-rs`.
- Frontend : Vue 3 + Vite ; le résultat du build est embarqué dans le binaire via `rust-embed`.
- Architecture et développement : [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) et [CLAUDE.md](../CLAUDE.md).

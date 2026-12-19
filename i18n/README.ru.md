# 9router-rs

> Полная документация — в главном [README](../README.md) (на индонезийском). Эта страница — лишь краткое описание.

9router-rs — порт [9Router](https://github.com/decolua/9router) на Rust + Vue:
локальный AI-шлюз с одним OpenAI-совместимым эндпоинтом
(`http://localhost:20228/v1`), маршрутизацией на 40+ апстрим-провайдеров,
автоматическим фолбэком между моделями и аккаунтами, экономией токенов через RTK
и панелью управления на Vue.

## Быстрый старт

```bash
cp .env.example .env        # замените JWT_SECRET и INITIAL_PASSWORD
npm install                 # только для сборки фронтенда (Node)
npm run build               # Vue -> vue-dist/
cargo build --release       # бинарник Rust (Vue встроен)
./target/release/9router-rs      # порт 20228
```

Или через Docker: `docker build -t 9router-rs .` — см. [DOCKER.md](../DOCKER.md).

## Кратко

- Бэкенд: Rust + Axum; БД: SQLite (SQLx), каталог данных по умолчанию `~/.9router-rs`.
- Фронтенд: Vue 3 + Vite; результат сборки встраивается в бинарник через `rust-embed`.
- Архитектура и разработка: [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) и [CLAUDE.md](../CLAUDE.md).

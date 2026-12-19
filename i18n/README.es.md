# 9router-rs

> La documentación completa está en el [README principal](../README.md) (en indonesio). Esta página es solo un resumen breve.

9router-rs es un port a Rust + Vue de [9Router](https://github.com/decolua/9router):
una puerta de enlace de IA local con un único endpoint compatible con OpenAI
(`http://localhost:20228/v1`), enrutamiento a más de 40 proveedores upstream,
reserva automática entre modelos y cuentas, ahorro de tokens con RTK
y un panel Vue para gestionarlo todo.

## Inicio rápido

```bash
cp .env.example .env        # cambia JWT_SECRET e INITIAL_PASSWORD
npm install                 # solo para compilar el frontend (Node)
npm run build               # Vue -> vue-dist/
cargo build --release       # binario Rust (Vue incrustado)
./target/release/9router-rs      # puerto 20228
```

O con Docker: `docker build -t 9router-rs .` — consulta [DOCKER.md](../DOCKER.md).

## Resumen

- Backend: Rust + Axum; BD: SQLite (SQLx), directorio de datos predeterminado `~/.9router-rs`.
- Frontend: Vue 3 + Vite; el resultado de la compilación se incrusta en el binario con `rust-embed`.
- Arquitectura y desarrollo: [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) y [CLAUDE.md](../CLAUDE.md).

# 9router-rs

> مستندات کامل در [README اصلی](../README.md) (به زبان اندونزیایی) است. این صفحه فقط خلاصه کوتاهی است.

9router-rs پورت Rust + Vue از [9Router](https://github.com/decolua/9router) است:
یک دروازه‌ی هوش مصنوعی محلی با یک نقطه پایانی سازگار با OpenAI
(`http://localhost:20228/v1`) که ترافیک را به بیش از ۴۰ ارائه‌دهنده بالادستی مسیریابی می‌کند،
بین مدل‌ها و حساب‌ها به‌صورت خودکار جایگزین (fallback) می‌کند، با RTK توکن صرفه‌جویی می‌کند
و داشبورد Vue برای مدیریت همه‌چیز دارد.

## شروع سریع

```bash
cp .env.example .env        # مقدار JWT_SECRET و INITIAL_PASSWORD را عوض کنید
npm install                 # فقط برای build فرانت‌اند (Node)
npm run build               # Vue -> vue-dist/
cargo build --release       # باینری Rust (Vue داخل آن جاسازی شده)
./target/release/9router-rs      # پورت 20228
```

یا با Docker: `docker build -t 9router-rs .` — ببینید [DOCKER.md](../DOCKER.md).

## خلاصه

- بک‌اند: Rust + Axum؛ دیتابیس: SQLite (SQLx)، پوشه داده پیش‌فرض `~/.9router-rs`
- فرانت‌اند: Vue 3 + Vite؛ خروجی build با `rust-embed` داخل باینری جاسازی می‌شود
- معماری و توسعه: [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) و [CLAUDE.md](../CLAUDE.md)

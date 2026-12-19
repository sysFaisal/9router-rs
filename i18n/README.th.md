# 9router-rs

> เอกสารฉบับเต็มอยู่ที่ [README หลัก](../README.md) (ภาษาอินโดนีเซีย) หน้านี้เป็นเพียงสรุปสั้น ๆ

9router-rs คือพอร์ต Rust + Vue ของ [9Router](https://github.com/decolua/9router):
เกตเวย์ AI ในเครื่องที่มี endpoint เดียวที่เข้ากันได้กับ OpenAI
(`http://localhost:20228/v1`) ส่งเส้นทางไปยังผู้ให้บริการต้นน้ำกว่า 40 ราย
สำรองอัตโนมัติระหว่างโมเดลและบัญชี ประหยัดโทเค็นด้วย RTK
และแดชบอร์ด Vue สำหรับจัดการทุกอย่าง

## เริ่มต้นด่วน

```bash
cp .env.example .env        # เปลี่ยน JWT_SECRET และ INITIAL_PASSWORD
npm install                 # เฉพาะตอน build frontend (Node)
npm run build               # Vue -> vue-dist/
cargo build --release       # ไบนารี Rust (ฝัง Vue ไว้)
./target/release/9router-rs      # พอร์ต 20228
```

หรือใช้ Docker: `docker build -t 9router-rs .` — ดู [DOCKER.md](../DOCKER.md)

## สรุป

- Backend: Rust + Axum; DB: SQLite (SQLx), ไดเรกทอรีข้อมูลเริ่มต้น `~/.9router-rs`
- Frontend: Vue 3 + Vite ผลลัพธ์ build ฝังอยู่ในไบนารีผ่าน `rust-embed`
- สถาปัตยกรรมและการพัฒนา: [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) และ [CLAUDE.md](../CLAUDE.md)

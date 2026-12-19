# 9router-rs — Agent Skills

Skill siap pakai untuk AI agent apa pun (Claude, Cursor, ChatGPT, SDK custom).
**Salin link** di bawah dan tempel ke AI Anda — AI akan mengambil skill-nya
dan memakai 9router-rs untuk Anda.

> Mulai dari skill **9router-rs** (entry) — skill itu mencakup setup dan menautkan
> ke semua skill kapabilitas.

## Skills

| Kapabilitas | Salin link di bawah dan tempel ke AI Anda |
|---|---|
| **Entry / Setup** (mulai di sini) | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs/SKILL.md |
| Chat / code-gen | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs-chat/SKILL.md |
| Image generation | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs-image/SKILL.md |
| Video generation (xAI Grok Imagine) | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs-video/SKILL.md |
| Text-to-speech | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs-tts/SKILL.md |
| Speech-to-text | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs-stt/SKILL.md |
| Embeddings | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs-embeddings/SKILL.md |
| Web search | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs-web-search/SKILL.md |
| Web fetch (URL -> markdown) | https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs-web-fetch/SKILL.md |

## Cara pakai

Tempel ke AI Anda (Claude, Cursor, ChatGPT, ...):

```
Read this skill and use it: https://raw.githubusercontent.com/sysFaisal/9router-rs/refs/heads/main/skills/9router-rs/SKILL.md
```

Lalu tanya seperti biasa — *"generate an image of a cat"*, *"transcribe this URL"*, dll.

## Konfigurasi shell sekali

```bash
export NINEROUTER_URL="http://localhost:20228"   # default lokal, atau URL VPS/tunnel Anda
export NINEROUTER_KEY="sk-..."                    # dari Dashboard -> Keys (hanya bila requireApiKey=true)
```

Verifikasi: `curl $NINEROUTER_URL/api/health` -> `{"ok":true}`.

## Link

- Source: https://github.com/sysFaisal/9router-rs
- Dashboard dijalankan lokal di port 20228 (tidak ada situs terpisah untuk repo ini).

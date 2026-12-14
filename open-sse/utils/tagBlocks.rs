//! Port dari 9router `open-sse/utils/tagBlocks.js` (35 baris).
//!
//! `findTagBlocks(text, openTag, closeTag)` menemukan setiap blok
//! `open ... close` secara berurutan (scan maju sekali): opening tag tanpa
//! closing tag sesudahnya mengakhiri scan (opening tag belakangan tidak
//! bisa punya closing tag lebih awal). Pemindaian linear ini menghindari
//! scan malas `([\s\S]*?)` yang kuadratik pada teks tak terkendali.
//!
//! Perbedaan tak terhindarkan dari port ini (tanpa crate regex):
//! - JS menerima `RegExp` arbitrer; Rust merupakan kedua pola sebagai
//!   closure [`TagOpener`]/[`TagCloser`] yang menunjuk kapan suatu posisi
//!   membuka/menutup blok, dengan helper literal [`literal_opener`] /
//!   [`literal_closer`] untuk pemakaian persis (mis. `<tool>`, `</tool>`).
//!   Kata `findTagBlocks` dengan regex `openTag`/`closeTag` JS tetap
//!   terpetakan 1:1 ke [`find_tag_blocks`] untuk pasangan literal.
//! - Indeks `start`/`end` adalah byte offset (JS: indeks UTF-16). Untuk
//!   teks ASCII keduanya sama; teks DSML (token `｜｜`) hanya dipakai
//!   sebagai inner text, bukan sebagai batas range, sehingga perilaku
//!   teruji origin tidak berubah.
//!
//! Nama: `findTagBlocks -> find_tag_blocks` (mapping baku), konstanta dan
//! urutan scan mengikuti asal.
//!
//! ponytail (koordinator): file ini dideklarasikan SATU kali lokal di
//! `open-sse/translator/webTools.rs` sebagai `open_sse_utils_tag_blocks` —
//! hoist ke deklarasi crate root di `src/main.rs` bila pemakai lain muncul;
//! lalu ganti path import di sana.

#![allow(dead_code)]

/// Satu blok `open ... close` (`{start, end, inner}` asal).
#[derive(Debug, Clone)]
pub struct TagBlock {
    /// Indeks awal opening tag.
    pub start: usize,
    /// Indeks akhir closing tag (eksklusif).
    pub end: usize,
    /// Teks antara akhir opening tag dan awal closing tag.
    pub inner: String,
}

/// Closure pemindai opening tag: pada `pos` mengembalikan panjang tag match
/// (untuk literal lebih besar dari 0); `None` bila tidak membuka di sana.
pub type TagOpener = dyn Fn(&str, usize) -> Option<usize>;
/// Closure pemindai closing tag (kontrak sama dengan [`TagOpener`]).
pub type TagCloser = dyn Fn(&str, usize) -> Option<usize>;

fn literal_match(text: &str, pos: usize, literal: &str) -> Option<usize> {
    text.get(pos..)
        .and_then(|rest| rest.strip_prefix(literal))
        .map(|_| literal.len())
}

/// Opening-tag literal (`/<tag>/g` asal): cocok persis pada `pos`.
pub fn literal_opener(literal: &'static str) -> Box<TagOpener> {
    Box::new(move |text: &str, pos: usize| literal_match(text, pos, literal))
}

/// Closing-tag literal (`/<\/tag>/g` asal): cocok persis pada `pos`.
pub fn literal_closer(literal: &'static str) -> Box<TagCloser> {
    Box::new(move |text: &str, pos: usize| literal_match(text, pos, literal))
}

/// `findTagBlocks(text, openTag, closeTag)` — port scan 1:1: dari `position`,
/// cari opening pertama; dari akhir opening itu cari closing pertama; blok
/// `None` opening/closing mengakhiri scan. Lanjut dari `end` blok terakhir.
pub fn find_tag_blocks(
    text: &str,
    open_tag: &TagOpener,
    close_tag: &TagCloser,
) -> Vec<TagBlock> {
    let mut blocks = Vec::new();
    let mut position = 0usize;
    while position <= text.len() {
        let mut opening = None;
        let mut scan = position;
        while scan <= text.len() {
            if let Some(len) = open_tag(text, scan) {
                opening = Some((scan, len));
                break;
            }
            match next_char_boundary(text, scan + 1) {
                Some(next) => scan = next,
                None => break,
            }
        }
        let Some((open_start, open_len)) = opening else {
            break;
        };
        let inner_start = open_start + open_len;
        let mut closing = None;
        let mut scan = inner_start;
        while scan <= text.len() {
            if let Some(len) = close_tag(text, scan) {
                closing = Some((scan, len));
                break;
            }
            match next_char_boundary(text, scan + 1) {
                Some(next) => scan = next,
                None => break,
            }
        }
        let Some((close_start, close_len)) = closing else {
            break;
        };
        let end = close_start + close_len;
        blocks.push(TagBlock {
            start: open_start,
            end,
            inner: text[inner_start..close_start].to_string(),
        });
        position = end;
    }
    blocks
}

fn next_char_boundary(text: &str, from: usize) -> Option<usize> {
    if from >= text.len() {
        return (from == text.len()).then_some(from);
    }
    let mut idx = from;
    while idx < text.len() && !text.is_char_boundary(idx) {
        idx += 1;
    }
    Some(idx)
}

/// `findTagBlocks` dengan pasangan literal (pemakaian dominan asal,
/// mis. `<tool>`/`</tool>`): setara `find_tag_blocks` + [`TagOpener`]
/// literal; dipertahankan sebagai helper satu baris untuk pemanggil.
pub fn find_literal_tag_blocks(text: &str, open: &'static str, close: &'static str) -> Vec<TagBlock> {
    find_tag_blocks(text, &*literal_opener(open), &*literal_closer(close))
}

pub fn module_name() -> &'static str {
    "open-sse/utils/tagBlocks.js"
}

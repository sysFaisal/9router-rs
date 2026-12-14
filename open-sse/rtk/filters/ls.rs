//! port dari 9router `open-sse/rtk/filters/ls.js`.
//! Port of compact_ls (rtk/src/cmds/system/ls.rs:154-232)
//! Input: `ls -la` style output. Output: compact "name/  (dirs)\nname  size"

#![allow(dead_code)]

use super::super::constants::{LS_EXT_SUMMARY_TOP, LS_NOISE_DIRS};

/// `ls.filterName` asal.
pub const FILTER_NAME: &str = "ls";

const LS_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Padanan `LS_DATE_RE = /\s+(Jan|...|Dec)\s+\d{1,2}\s+(\d{4}|\d{2}:\d{2})\s+/` asal.
/// Mengembalikan (index, panjang match, index grup tanggal akhir tidak dipakai).
fn lsDateMatch(line: &str) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // \s+ lalu bulan
        let mut j = i;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        let Some(month) = LS_MONTHS.iter().find(|m| line[j..].starts_with(**m)) else {
            i = j.max(i + 1);
            continue;
        };
        let after_month = j + month.len();
        // \s+\d{1,2}
        if after_month >= bytes.len() || !bytes[after_month].is_ascii_whitespace() {
            i = j + 1;
            continue;
        }
        let mut k = after_month;
        while k < bytes.len() && bytes[k].is_ascii_whitespace() {
            k += 1;
        }
        let day_start = k;
        while k < bytes.len() && bytes[k].is_ascii_digit() {
            k += 1;
        }
        if !(1..=2).contains(&(k - day_start)) {
            i = j + 1;
            continue;
        }
        // \s+(\d{4}|\d{2}:\d{2})
        if k >= bytes.len() || !bytes[k].is_ascii_whitespace() {
            i = j + 1;
            continue;
        }
        let mut m = k;
        while m < bytes.len() && bytes[m].is_ascii_whitespace() {
            m += 1;
        }
        let year_start = m;
        let mut p = m;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        let four_digits = p - year_start == 4;
        let hhmm = p - year_start == 2
            && p < bytes.len()
            && bytes[p] == b':'
            && p + 2 < bytes.len() + 1
            && p + 3 <= bytes.len()
            && bytes[p + 1].is_ascii_digit()
            && bytes[p + 2].is_ascii_digit();
        if !four_digits && !hhmm {
            i = j + 1;
            continue;
        }
        let after_time = if four_digits { p } else { p + 3 };
        // \s+
        if after_time >= bytes.len() || !bytes[after_time].is_ascii_whitespace() {
            i = j + 1;
            continue;
        }
        let mut q = after_time;
        while q < bytes.len() && bytes[q].is_ascii_whitespace() {
            q += 1;
        }
        return Some((i, q - i));
    }
    None
}

struct Parsed {
    file_type: char,
    size: i64,
    name: String,
}

fn humanSize(bytes: i64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1}M", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1}K", bytes as f64 / 1024.0)
    } else {
        format!("{}B", bytes)
    }
}

fn parseLsLine(line: &str) -> Option<Parsed> {
    let (index, len) = lsDateMatch(line)?;
    let name = &line[index + len..];
    let before_date = &line[..index];
    let before_parts: Vec<&str> = before_date.split_whitespace().collect();
    if before_parts.len() < 4 {
        return None;
    }

    let perms = before_parts[0];
    let file_type = perms.chars().next().unwrap_or(' ');

    // size = rightmost parseable number before the date
    // JS: Number(p) integer && String(n) === p (canonical decimal, no leading zeros except "0").
    let mut size: i64 = 0;
    for part in before_parts.iter().rev() {
        if let Ok(n) = part.parse::<i64>() {
            if n.to_string() == *part {
                size = n;
                break;
            }
        }
    }
    Some(Parsed { file_type, size, name: name.to_string() })
}

pub fn ls(input: &str) -> String {
    let mut dirs: Vec<String> = Vec::new();
    let mut files: Vec<(String, String)> = Vec::new(); // [name, sizeStr]
    let mut by_ext: Vec<(String, usize)> = Vec::new(); // JS Map: insertion order

    for line in input.split('\n') {
        if line.starts_with("total ") || line.is_empty() {
            continue;
        }
        let Some(parsed) = parseLsLine(line) else { continue };
        if parsed.name == "." || parsed.name == ".." {
            continue;
        }

        // Rust ls.rs: noise dirs stay visible by name, their contents are skipped
        if LS_NOISE_DIRS.contains(&parsed.name.as_str()) {
            dirs.push(parsed.name);
            continue;
        }

        if parsed.file_type == 'd' {
            dirs.push(parsed.name);
        } else if parsed.file_type == '-' || parsed.file_type == 'l' {
            let dot = parsed.name.rfind('.');
            let ext = match dot {
                Some(d) if d > 0 => parsed.name[d..].to_string(),
                _ => "no ext".to_string(),
            };
            match by_ext.iter_mut().find(|(e, _)| *e == ext) {
                Some((_, c)) => *c += 1,
                None => by_ext.push((ext, 1)),
            }
            files.push((parsed.name, humanSize(parsed.size)));
        }
    }

    if dirs.is_empty() && files.is_empty() {
        return input.to_string();
    }

    let mut out = String::new();
    for d in &dirs {
        out += &format!("{}/\n", d);
    }
    for (name, size) in &files {
        out += &format!("{}  {}\n", name, size);
    }

    // Summary line (Rust port)
    let mut summary = format!("\nSummary: {} files, {} dirs", files.len(), dirs.len());
    if !by_ext.is_empty() {
        let mut ext: Vec<&(String, usize)> = by_ext.iter().collect();
        // JS: sort((a, b) => b[1] - a[1]) — stabil; urutan awal = urutan sisip Map.
        ext.sort_by(|a, b| b.1.cmp(&a.1));
        let parts: Vec<String> = ext.iter().take(LS_EXT_SUMMARY_TOP).map(|(e, c)| format!("{} {}", c, e)).collect();
        summary += &format!(" ({})", parts.join(", "));
        // JS menambahkan ", +N more" SEBELUM ')' bila ext.length > TOP.
        if ext.len() > LS_EXT_SUMMARY_TOP {
            // Sisippkan sebelum ')' terakhir.
            summary.truncate(summary.len() - 1);
            summary += &format!(", +{} more)", ext.len() - LS_EXT_SUMMARY_TOP);
        }
    }

    out + &summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_ls_la() {
        let input = "total 8\ndrwxr-xr-x  2 a a 4096 Jan  1  2024 src\n-rw-r--r--  1 a a 2048 Jan  1  2024 main.rs\n-rw-r--r--  1 a a  512 Jan  1 12:30 notes.txt";
        let out = ls(input);
        assert!(out.contains("src/\n"), "{}", out);
        assert!(out.contains("main.rs  2.0K\n"), "{}", out);
        assert!(out.contains("notes.txt  512B\n"), "{}", out);
        assert!(out.contains("Summary: 2 files, 1 dirs"), "{}", out);
    }

    #[test]
    fn noise_dir_shown_by_name_only() {
        let input = "drwxr-xr-x  2 a a 4096 Jan  1  2024 node_modules";
        assert_eq!(ls(input), "node_modules/\n\nSummary: 0 files, 1 dirs");
    }

    #[test]
    fn unparsable_passthrough() {
        assert_eq!(ls("just text\nmore text"), "just text\nmore text");
    }

    #[test]
    fn human_size_units() {
        assert_eq!(humanSize(512), "512B");
        assert_eq!(humanSize(2048), "2.0K");
        assert_eq!(humanSize(2_097_152), "2.0M");
    }
}

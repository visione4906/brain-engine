//! A faithful port of sources.py `spans_of`. VARIABLE NAMES ARE KEPT CLOSE
//! ON PURPOSE so the two can be diffed by eye - this is the one place where
//! two implementations of the same algorithm have to agree, and the count
//! comparison in verify.rs is what proves they do.
//!
//! Same constants, same char-offset addressing. A single-line transcript
//! arrives as one huge block and takes the window path WITHOUT being a
//! special case, exactly as the python does.

pub const TARGET_WORDS: usize = 150;
pub const MIN_WORDS: usize = 40;
pub const STRIDE_WORDS: usize = 100;

/// (start_char, end_char, start_line, end_line, span_text)
pub type SpanTuple = (usize, usize, usize, usize, String);

/// The decode ladder from build_sources_pdf.py and sources.py read_text:
/// utf-8, then cp1252, then latin-1. A large part of the corpus is cp1252
/// and utf-8 with errors=replace was silently corrupting it.
pub fn read_text(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    // cp1252: latin-1 except for 27 defined codepoints in 0x80-0x9F.
    // Undefined bytes in that range fall through to latin-1's mapping,
    // which is what python's cp1252 decode would refuse - so this is the
    // last rung of the ladder and the two agree on every byte that
    // decodes at all.
    const CP1252_HIGH: [char; 32] = [
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{8D}',
        '\u{017D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{9D}', '\u{017E}', '\u{0178}',
    ];
    bytes
        .iter()
        .map(|b| match b {
            0x80..=0x9F => CP1252_HIGH[(*b - 0x80) as usize],
            other => *other as char,
        })
        .collect()
}

/// Fold to ASCII. The console here is cp1252 and corpus filenames carry
/// fullwidth quotes and emoji that crash a print. Fold at the door.
pub fn fold(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect()
}

/// Char index of every line start, for line_no.
fn line_starts(text: &[char]) -> Vec<usize> {
    let mut line_at = vec![0usize];
    for (i, ch) in text.iter().enumerate() {
        if *ch == '\n' {
            line_at.push(i + 1);
        }
    }
    line_at
}

fn line_no(line_at: &[usize], cpos: usize) -> usize {
    let (mut lo, mut hi) = (0usize, line_at.len() - 1);
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        if line_at[mid] <= cpos {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo + 1
}

/// Split on blank lines, the way python's `re.split(r"\n\s*\n", text)` does,
/// returning (start_char, end_char, block_text) for non-blank parts.
fn blocks_of(chars: &[char]) -> Vec<(usize, usize, String)> {
    let n = chars.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut start = 0usize;
    while i < n {
        if chars[i] == '\n' {
            // a separator is \n, then any whitespace, then \n
            let mut j = i + 1;
            while j < n && chars[j].is_whitespace() && chars[j] != '\n' {
                j += 1;
            }
            if j < n && chars[j] == '\n' {
                let part: String = chars[start..i].iter().collect();
                if !part.trim().is_empty() {
                    out.push((start, i, part));
                }
                start = j + 1;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    let part: String = chars[start..n].iter().collect();
    if !part.trim().is_empty() {
        out.push((start, n, part));
    }
    out
}

/// Word boundaries inside a block, as char offsets relative to the block:
/// (start, end) of every \S+ run, mirroring python's re.finditer(r"\S+").
fn word_spans(part: &[char]) -> (Vec<usize>, Vec<usize>) {
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    let mut i = 0usize;
    while i < part.len() {
        if !part[i].is_whitespace() {
            let s = i;
            while i < part.len() && !part[i].is_whitespace() {
                i += 1;
            }
            starts.push(s);
            ends.push(i);
        } else {
            i += 1;
        }
    }
    (starts, ends)
}

pub fn spans_of(text: &str) -> Vec<SpanTuple> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let chars: Vec<char> = text.chars().collect();
    let blocks = blocks_of(&chars);
    if blocks.is_empty() {
        return Vec::new();
    }
    let line_at = line_starts(&chars);
    let slice = |s: usize, e: usize| -> String { chars[s..e].iter().collect() };

    let mut out: Vec<SpanTuple> = Vec::new();
    let mut emit = |out: &mut Vec<SpanTuple>, s: usize, e: usize| {
        out.push((
            s,
            e,
            line_no(&line_at, s),
            line_no(&line_at, e.saturating_sub(1)),
            slice(s, e),
        ));
    };

    let mut acc_start: Option<usize> = None;
    let mut acc_words = 0usize;

    for (s, e, part) in &blocks {
        let part_chars: Vec<char> = part.chars().collect();
        let nwords = part.split_whitespace().count();
        if nwords > 2 * TARGET_WORDS {
            if let Some(a) = acc_start {
                emit(&mut out, a, *s);
                acc_start = None;
                acc_words = 0;
            }
            // overlapping word windows over one big block. python builds
            // offs = [0] + every word END, so offs[j] is the end of word j-1
            // for j >= 1, and starts[i] is the start of word i.
            let (starts, ends) = word_spans(&part_chars);
            let mut offs = vec![0usize];
            offs.extend(ends.iter().copied());
            let mut i = 0usize;
            while i < nwords {
                let j = (i + TARGET_WORDS).min(nwords);
                emit(&mut out, s + starts[i], s + offs[j]);
                if j == nwords {
                    break;
                }
                i += STRIDE_WORDS;
            }
            continue;
        }
        if acc_start.is_none() {
            acc_start = Some(*s);
            acc_words = nwords;
        } else {
            acc_words += nwords;
        }
        if acc_words >= TARGET_WORDS {
            emit(&mut out, acc_start.unwrap(), *e);
            acc_start = None;
            acc_words = 0;
        }
    }

    let last_end = blocks[blocks.len() - 1].1;
    if let Some(a) = acc_start {
        if acc_words >= MIN_WORDS.min(TARGET_WORDS) {
            emit(&mut out, a, last_end);
        } else if !out.is_empty() {
            // tail too small to stand alone: extend the last span
            let (s0, _, l0, _, _) = out[out.len() - 1].clone();
            let idx = out.len() - 1;
            out[idx] = (
                s0,
                last_end,
                l0,
                line_no(&line_at, last_end.saturating_sub(1)),
                slice(s0, last_end),
            );
        } else {
            emit(&mut out, a, last_end);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_paragraphs_pack_into_one_span_when_small() {
        let text = "alpha beta gamma\n\ndelta epsilon\n\nzeta eta theta";
        let sp = spans_of(text);
        // every block is far under TARGET_WORDS, so they accumulate and the
        // tail is emitted once at the end
        assert_eq!(sp.len(), 1);
        assert_eq!(sp[0].0, 0);
        assert_eq!(sp[0].1, text.chars().count());
        assert_eq!(sp[0].2, 1, "starts on line 1");
    }

    #[test]
    fn a_single_line_block_takes_the_window_path_and_windows_overlap() {
        // 400 words on one line: > 2 * TARGET_WORDS, so windows of 150
        // starting every 100 words -> starts at word 0, 100, 200, 300
        let words: Vec<String> = (0..400).map(|i| format!("w{i}")).collect();
        let text = words.join(" ");
        let sp = spans_of(&text);
        assert_eq!(sp.len(), 4, "expected four windows, got {}", sp.len());
        assert_eq!(sp[0].0, 0);
        // overlap: window 1 starts at word 100, window 0 covers words 0..150,
        // so the second window begins before the first one ends
        assert!(sp[1].0 < sp[0].1, "windows did not overlap");
        // and the overlap is TARGET - STRIDE = 50 words
        let first: Vec<&str> = sp[0].4.split_whitespace().collect();
        let second: Vec<&str> = sp[1].4.split_whitespace().collect();
        assert_eq!(first.len(), TARGET_WORDS);
        let overlap = first.iter().filter(|w| second.contains(w)).count();
        assert_eq!(overlap, TARGET_WORDS - STRIDE_WORDS);
    }

    #[test]
    fn the_last_window_ends_at_the_last_word() {
        let words: Vec<String> = (0..400).map(|i| format!("w{i}")).collect();
        let text = words.join(" ");
        let sp = spans_of(&text);
        let last = sp.last().unwrap();
        assert_eq!(last.1, text.chars().count());
    }

    #[test]
    fn crlf_is_normalised_before_offsets_are_taken() {
        let a = spans_of("one two\r\n\r\nthree four");
        let b = spans_of("one two\n\nthree four");
        assert_eq!(a.len(), b.len());
        assert_eq!(a[0].1, b[0].1);
    }

    #[test]
    fn cp1252_high_bytes_decode_the_way_python_does() {
        // 0x93 and 0x94 are curly double quotes in cp1252, not latin-1
        let s = read_text(&[0x93, b'h', b'i', 0x94]);
        assert_eq!(s, "\u{201C}hi\u{201D}");
        // valid utf-8 wins the first rung
        assert_eq!(read_text("plain".as_bytes()), "plain");
    }
}

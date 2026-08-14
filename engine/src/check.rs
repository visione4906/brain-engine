//! The checks that cost almost nothing and would be humiliating to fail.
//!
//! NOTE ON WHY THE FORBIDDEN WORDS ARE ASSEMBLED AT RUNTIME. `agnosticism`
//! greps the whole of src/, and this file lives in src/. A literal in the
//! list would make the check fail on its own definition, so the words are
//! built from halves and never appear whole in any source file here.

use std::path::Path;

/// The forbidden business words. Lowercased comparison. This list is the
/// enforcement of spec section 1 and it must never gain an allowlist.
fn forbidden() -> [String; 3] {
    [
        ["vy", "shun"].concat(),
        ["jewel", "lery"].concat(),
        ["shop", "ify"].concat(),
    ]
}

pub fn agnosticism(engine_src: &Path) -> Result<(), String> {
    let words = forbidden();
    let mut hits = Vec::new();
    let mut scanned = 0usize;
    for entry in walkdir::WalkDir::new(engine_src) {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().is_file() {
            continue;
        }
        scanned += 1;
        let text = std::fs::read_to_string(entry.path())
            .unwrap_or_default()
            .to_lowercase();
        for w in &words {
            if text.contains(w.as_str()) {
                hits.push(format!("{} contains {:?}", entry.path().display(), w));
            }
        }
    }
    if hits.is_empty() {
        Ok(())
    } else {
        Err(format!("{} of {} files:\n{}", hits.len(), scanned, hits.join("\n")))
    }
}

/// The seven vocabularies, Rust side against Python side, both directions.
///
/// situation_types.py is the one vocabulary home and it is untouchable. The
/// enums are its Rust half. Nothing stops the two drifting except this, so
/// it reports a difference in EITHER direction and prints both sets: a value
/// Python has and Rust does not is a file that will fail to load, and a value
/// Rust has and Python does not is a value nothing can ever legally write.
pub fn vocab_parity(py: &Path) -> Result<(), String> {
    use crate::model::situation::{
        ActionType, AlreadyTried, CashPosition, Channel, Constraint, Headcount, Stage,
    };

    let text = std::fs::read_to_string(py).map_err(|e| format!("{}: {e}", py.display()))?;
    let axes: [(&str, Vec<&str>); 7] = [
        ("STAGES", Stage::all()),
        ("CONSTRAINTS", Constraint::all()),
        ("CASH_POSITIONS", CashPosition::all()),
        ("CHANNELS", Channel::all()),
        ("HEADCOUNTS", Headcount::all()),
        ("TRIED", AlreadyTried::all()),
        ("ACTION_TYPES", ActionType::all()),
    ];

    let mut problems = Vec::new();
    for (dict, rust) in axes {
        let py_keys = match dict_keys(&text, dict) {
            Some(k) => k,
            None => {
                problems.push(format!("{dict}: no such dict in {}", py.display()));
                continue;
            }
        };
        let missing_in_rust: Vec<&String> =
            py_keys.iter().filter(|k| !rust.contains(&k.as_str())).collect();
        let missing_in_py: Vec<&&str> =
            rust.iter().filter(|r| !py_keys.iter().any(|k| k == *r)).collect();
        if !missing_in_rust.is_empty() || !missing_in_py.is_empty() {
            problems.push(format!(
                "{dict}: python has {py_keys:?}, rust has {rust:?}\n      \
                 in python only: {missing_in_rust:?}\n      \
                 in rust only:   {missing_in_py:?}"
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n    "))
    }
}

/// The opposition pairs, Rust side against situation_types.py's OPPOSES,
/// both directions, order-insensitive within a pair. A pair in one and
/// not the other silently changes which counter-cases a proposal shows.
pub fn opposes_parity(py: &Path) -> Result<(), String> {
    use crate::model::situation::OPPOSES;

    let text = std::fs::read_to_string(py).map_err(|e| format!("{}: {e}", py.display()))?;
    let start = text.find("OPPOSES = [").ok_or("situation_types.py has no OPPOSES = [ block")?;
    let body = &text[start..];
    let end = body.find("\n]").ok_or("OPPOSES block never closes")?;
    let mut py_pairs: Vec<(String, String)> = Vec::new();
    for line in body[..end].lines() {
        let t = line.trim_start();
        if !t.starts_with("(\"") {
            continue;
        }
        let inner: Vec<&str> = t
            .trim_start_matches('(')
            .split(',')
            .take(2)
            .map(|s| s.trim().trim_matches(|c| c == '"' || c == ')' || c == ','))
            .collect();
        if inner.len() == 2 {
            py_pairs.push((inner[0].to_string(), inner[1].to_string()));
        }
    }
    let norm = |a: &str, b: &str| {
        if a <= b {
            (a.to_string(), b.to_string())
        } else {
            (b.to_string(), a.to_string())
        }
    };
    let py_set: std::collections::BTreeSet<_> =
        py_pairs.iter().map(|(a, b)| norm(a, b)).collect();
    let rs_set: std::collections::BTreeSet<_> =
        OPPOSES.iter().map(|(a, b)| norm(a.wire(), b.wire())).collect();
    if py_set == rs_set {
        Ok(())
    } else {
        let py_only: Vec<_> = py_set.difference(&rs_set).collect();
        let rs_only: Vec<_> = rs_set.difference(&py_set).collect();
        Err(format!(
            "OPPOSES disagrees.\n      in python only: {py_only:?}\n      \
             in rust only:   {rs_only:?}"
        ))
    }
}

/// The trace stop list, Rust side against trace_provenance.py, both ways.
/// The engine cannot import python, so the list is copied; this is what
/// stops the copy drifting. A term in one and not the other changes which
/// spans a claim traces to, silently.
pub fn stop_list_parity(py: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(py).map_err(|e| format!("{}: {e}", py.display()))?;
    let start = text
        .find("STOP = set(\"\"\"")
        .ok_or("trace_provenance.py has no STOP = set(\"\"\" block")?
        + "STOP = set(\"\"\"".len();
    let body = &text[start..];
    let end = body.find("\"\"\"").ok_or("STOP block never closes")?;
    let mut py_words: Vec<&str> = body[..end].split_whitespace().collect();
    py_words.sort_unstable();
    py_words.dedup();

    let rust = crate::index::trace::STOP;
    let missing_in_rust: Vec<&&str> = py_words.iter().filter(|w| !rust.contains(w)).collect();
    let missing_in_py: Vec<&&str> = rust.iter().filter(|w| !py_words.contains(w)).collect();
    if missing_in_rust.is_empty() && missing_in_py.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "stop list drift: python has {} terms, rust has {}\n      \
             in python only: {missing_in_rust:?}\n      \
             in rust only:   {missing_in_py:?}",
            py_words.len(),
            rust.len()
        ))
    }
}

/// Pull one dict's keys out of the python source: from the `NAME = {` line
/// to the closing brace, taking every `    "key":` line. No regex crate -
/// the file is written in one style and this reads exactly that style.
fn dict_keys(text: &str, dict: &str) -> Option<Vec<String>> {
    let header = format!("{dict} = {{");
    let start = text.find(&header)? + header.len();
    let body = &text[start..];
    let end = body.find("\n}")?;
    let mut keys = Vec::new();
    for line in body[..end].lines() {
        let t = line.trim_start();
        if !t.starts_with('"') {
            continue;
        }
        let rest = &t[1..];
        if let Some(q) = rest.find('"') {
            if rest[q + 1..].starts_with(':') {
                keys.push(rest[..q].to_string());
            }
        }
    }
    Some(keys)
}

pub fn no_http(lock: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(lock).map_err(|e| e.to_string())?;
    let banned = ["reqwest", "hyper", "ureq", "curl", "isahc"];
    let hits: Vec<&str> = banned
        .iter()
        .copied()
        .filter(|b| text.contains(&format!("name = \"{}\"", b)))
        .collect();
    if hits.is_empty() {
        Ok(())
    } else {
        Err(format!("HTTP-capable crates in Cargo.lock: {:?}", hits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn agnosticism_catches_a_planted_word() {
        let dir = std::env::temp_dir().join("brain_t1_agno");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut f = std::fs::File::create(dir.join("bad.rs")).unwrap();
        // assembled, never written whole into this file
        writeln!(f, "// mentions {} by name", ["vy", "shun"].concat()).unwrap();
        assert!(agnosticism(&dir).is_err());
    }

    #[test]
    fn agnosticism_passes_a_clean_tree() {
        let dir = std::env::temp_dir().join("brain_t1_agno_clean");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("fine.rs"), "// nothing to see").unwrap();
        assert!(agnosticism(&dir).is_ok());
    }

    #[test]
    // IGNORED IN THE PUBLIC REPOSITORY. This test compares the Rust
    // implementation against the Python reference (situation_types.py,
    // trace_provenance.py), which lives beside the private corpus and is
    // not part of this repo. The parity it checks is real and still runs
    // in the private tree; here there is nothing to compare against.
    #[ignore]
    fn vocab_parity_holds_against_the_real_python() {
        let py = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("situation_types.py");
        vocab_parity(&py).unwrap();
    }

    #[test]
    // IGNORED IN THE PUBLIC REPOSITORY. This test compares the Rust
    // implementation against the Python reference (situation_types.py,
    // trace_provenance.py), which lives beside the private corpus and is
    // not part of this repo. The parity it checks is real and still runs
    // in the private tree; here there is nothing to compare against.
    #[ignore]
    fn stop_list_parity_holds_against_the_real_python() {
        let py = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("trace_provenance.py");
        stop_list_parity(&py).unwrap();
    }

    #[test]
    // IGNORED IN THE PUBLIC REPOSITORY. This test compares the Rust
    // implementation against the Python reference (situation_types.py,
    // trace_provenance.py), which lives beside the private corpus and is
    // not part of this repo. The parity it checks is real and still runs
    // in the private tree; here there is nothing to compare against.
    #[ignore]
    fn vocab_parity_catches_a_value_python_has_and_rust_does_not() {
        let dir = std::env::temp_dir().join("brain_t5_vocab");
        std::fs::create_dir_all(&dir).unwrap();
        let real = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("situation_types.py");
        let text = std::fs::read_to_string(&real).unwrap();
        let planted = text.replace(
            "CHANNELS = {\n",
            "CHANNELS = {\n    \"carrier_pigeon\": \"not a real channel.\",\n",
        );
        let p = dir.join("situation_types.py");
        std::fs::write(&p, planted).unwrap();
        let err = vocab_parity(&p).unwrap_err();
        assert!(err.contains("carrier_pigeon"), "did not name the value: {err}");
    }

    #[test]
    fn no_http_catches_a_planted_dep() {
        let dir = std::env::temp_dir().join("brain_t1_http");
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("Cargo.lock");
        std::fs::write(&lock, "name = \"reqwest\"\n").unwrap();
        assert!(no_http(&lock).is_err());
    }
}

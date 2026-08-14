//! Ranked candidate spans for one claim. LEADS, NOT CITATIONS.

use super::build::{db_path, span_by_id};
use super::spans::fold;
use super::verify::open_index;
use crate::load::split_front_matter;
use std::path::Path;

/// THE SOURCE OF TRUTH FOR THIS LIST IS brain/trace_provenance.py's STOP.
/// It is copied here because the engine cannot import python, and
/// check::stop_list_parity re-reads that file and diffs the two sets on
/// every run so the copy cannot drift silently.
pub const STOP: &[&str] = &[
    "a", "actually", "all", "also", "an", "and", "any", "are", "as",
    "at", "be", "been", "being", "both", "but", "by", "can", "could",
    "did", "do", "does", "doing", "done", "each", "few", "for", "from",
    "get", "go", "going", "gonna", "got", "had", "has", "have", "having",
    "he", "her", "here", "his", "how", "i", "if", "in", "is", "it",
    "it's", "its", "just", "knew", "know", "knows", "like", "lot",
    "lots", "made", "make", "makes", "may", "me", "might", "more",
    "most", "must", "my", "need", "needs", "no", "not", "now", "of",
    "ok", "okay", "on", "one", "only", "or", "other", "our", "own",
    "people", "really", "right", "said", "same", "say", "says", "shall",
    "she", "should", "so", "some", "such", "take", "takes", "than",
    "that", "the", "their", "them", "then", "there", "these", "they",
    "thing", "things", "think", "thinks", "this", "those", "thought",
    "three", "time", "times", "to", "too", "took", "two", "us", "very",
    "want", "wanted", "wants", "was", "way", "ways", "we", "went",
    "were", "what", "when", "where", "which", "who", "whom", "whose",
    "why", "will", "with", "would", "yeah", "yes", "you", "your",
];

pub struct Lead {
    pub score: f32,
    pub path: String,
    pub start_char: i64,
    pub end_char: i64,
    pub start_line: i64,
    pub end_line: i64,
    pub snippet: String,
}

pub struct TraceResult {
    pub claim_file: String,
    pub source_field: String,
    pub terms: Vec<String>,
    pub documents: usize,
    pub spans: usize,
    pub matched: usize,
    pub leads: Vec<Lead>,
}

pub const BANNER: &str = "\
  EVERY ROW BELOW IS A LEAD, NOT A CITATION. Nothing here may be
  written into a source: field until a person opens the span and
  reads it.";

/// The probe: claim + evidence, lowercased alnum, len > 2, minus STOP.
/// Same rule as sources.py trace.
pub fn probe_terms(probe: &str) -> Vec<String> {
    let cleaned: String = probe
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    let mut terms: Vec<String> = cleaned
        .split_whitespace()
        .filter(|w| w.len() > 2 && !STOP.contains(w))
        .map(String::from)
        .collect();
    terms.sort();
    terms.dedup();
    terms
}

fn claim_probe(brain_root: &Path, cid: &str) -> Result<(String, String, String), String> {
    let dir = brain_root.join("claims");
    let rd = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut hit = None;
    for e in rd.filter_map(|e| e.ok()) {
        if e.file_name().to_string_lossy().starts_with(cid) {
            hit = Some(e.path());
            break;
        }
    }
    let p = hit.ok_or_else(|| format!("NO CLAIM FILE STARTS WITH {cid:?}"))?;
    let raw = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let (fm, _) = split_front_matter(&raw).map_err(|e| format!("{}: {e}", p.display()))?;
    let field = |key: &str| -> String {
        let want = format!("{key}:");
        let mut out = String::new();
        let mut taking = false;
        for line in fm.lines() {
            if line.starts_with(&want) {
                taking = true;
                let rest = line[want.len()..].trim();
                if rest != ">-" && rest != ">" && rest != "|" {
                    out.push_str(rest);
                }
                continue;
            }
            if taking {
                if line.starts_with(' ') || line.starts_with('\t') {
                    out.push(' ');
                    out.push_str(line.trim());
                } else {
                    break;
                }
            }
        }
        out.trim().to_string()
    };
    let name = p.file_name().unwrap().to_string_lossy().to_string();
    let probe = format!("{} {}", field("claim"), field("evidence"));
    Ok((name, field("source"), probe))
}

pub fn trace(brain_root: &Path, cid: &str, limit: usize) -> Result<TraceResult, String> {
    let (claim_file, source_field, probe) = claim_probe(brain_root, cid)?;
    let terms = probe_terms(&probe);
    if terms.is_empty() {
        return Err(format!("{cid}: no usable terms in claim+evidence text."));
    }
    let db = rusqlite::Connection::open(db_path(brain_root)).map_err(|e| e.to_string())?;
    let documents: i64 = db
        .query_row("SELECT count(*) FROM documents", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let spans: i64 = db
        .query_row("SELECT count(*) FROM spans", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;

    let index = open_index(brain_root)?;
    let schema = index.schema();
    let f_text = schema.get_field("text").map_err(|e| e.to_string())?;
    let f_id = schema.get_field("span_id").map_err(|e| e.to_string())?;
    let reader = index.reader().map_err(|e| e.to_string())?;
    let searcher = reader.searcher();

    // terms are OR'd, as sources.py does: a span matching any probe term is
    // a candidate, and BM25 decides the order
    let qp = tantivy::query::QueryParser::for_index(&index, vec![f_text]);
    let qtext = terms.join(" OR ");
    let query = qp.parse_query(&qtext).map_err(|e| e.to_string())?;

    let matched = searcher
        .search(&query, &tantivy::collector::Count)
        .map_err(|e| e.to_string())?;
    let top = searcher
        .search(&query, &tantivy::collector::TopDocs::with_limit(limit).order_by_score())
        .map_err(|e| e.to_string())?;

    let mut leads = Vec::new();
    for (score, addr) in top {
        let doc: tantivy::TantivyDocument = searcher.doc(addr).map_err(|e| e.to_string())?;
        let id = {
            use tantivy::schema::Value;
            doc.get_first(f_id).and_then(|v| v.as_u64())
        };
        let Some(id) = id else { continue };
        let row = span_by_id(&db, id)?;
        let flat: String = row.text.split_whitespace().collect::<Vec<_>>().join(" ");
        leads.push(Lead {
            score,
            path: row.path,
            start_char: row.start_char,
            end_char: row.end_char,
            start_line: row.start_line,
            end_line: row.end_line,
            snippet: fold(&flat).chars().take(150).collect(),
        });
    }
    Ok(TraceResult {
        claim_file,
        source_field,
        terms,
        documents: documents as usize,
        spans: spans as usize,
        matched,
        leads,
    })
}

pub fn render(r: &TraceResult) -> String {
    let mut out = vec![format!("  {}", fold(&r.claim_file))];
    out.push(format!(
        "  source field: {}",
        fold(&r.source_field).chars().take(76).collect::<String>()
    ));
    out.push(format!(
        "  probe terms ({}): {}{}",
        r.terms.len(),
        r.terms.iter().take(14).cloned().collect::<Vec<_>>().join(" "),
        if r.terms.len() > 14 { " ..." } else { "" }
    ));
    out.push(format!(
        "  searched {} spans across {} documents; {} spans matched at least one term\n",
        r.spans, r.documents, r.matched
    ));
    if r.leads.is_empty() {
        out.push("  NOTHING MATCHED. That is a finding, not an error.".to_string());
        return out.join("\n");
    }
    out.push(BANNER.to_string());
    out.push(String::new());
    for l in &r.leads {
        let where_ = if l.end_line > l.start_line {
            format!("lines {}-{}", l.start_line, l.end_line)
        } else {
            format!("chars {}-{}", l.start_char, l.end_char)
        };
        out.push(format!(
            "  {:7.2}  {}",
            l.score,
            fold(&l.path).chars().take(64).collect::<String>()
        ));
        out.push(format!("           {where_}"));
        out.push(format!("           {}\n", l.snippet));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_drops_stop_words_short_words_and_punctuation() {
        let t = probe_terms("The belief, and an assumption -- it is a THING you know!");
        // "the", "and", "an", "it", "is", "a", "you", "know", "thing" are all
        // in STOP or shorter than three characters
        assert_eq!(t, vec!["assumption", "belief"]);
    }

    #[test]
    fn terms_are_sorted_and_deduplicated_like_the_python() {
        let t = probe_terms("zebra apple zebra apple");
        assert_eq!(t, vec!["apple", "zebra"]);
    }

    #[test]
    fn the_stop_list_is_the_size_the_python_one_is() {
        assert_eq!(STOP.len(), 144, "the stop list lost or gained a term");
    }
}

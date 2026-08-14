//! MANIFEST.tsv -> SQLite (offsets) + Tantivy (text).
//!
//! Selection is the same rule as sources.py: class=raw with a word count,
//! plus top=empgens_chunks - the flagged exception, the only text form of
//! the binary papers. Derived text is never indexed: a condensed copy that
//! outranks its raw original is a citation pointing at a paraphrase.

use super::spans::{fold, read_text, spans_of};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tantivy::schema::{Schema, INDEXED, STORED, TEXT};

pub struct Row {
    pub path: String,
    pub top: String,
    pub class: String,
    pub sha256: String,
    pub bytes: u64,
    pub words: u64,
    /// The words column VERBATIM. sources.py selects on `words != ""`,
    /// which is a test for the column being present at all - binary rows
    /// carry an empty string, and a legitimately empty text file carries
    /// "0". Parsing to a number loses that distinction and drops the empty
    /// file, which is how this port disagreed with the oracle by exactly
    /// one document on 2026-08-12.
    pub words_raw: String,
}

pub fn manifest_rows(manifest: &Path) -> Result<Vec<Row>, String> {
    let text =
        std::fs::read_to_string(manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let mut lines = text.lines();
    let head: Vec<&str> = lines
        .next()
        .ok_or("MANIFEST.tsv is empty")?
        .split('\t')
        .collect();
    let col = |name: &str| -> Result<usize, String> {
        head.iter()
            .position(|h| *h == name)
            .ok_or_else(|| format!("MANIFEST.tsv has no {name} column"))
    };
    let (cp, ct, cc, cs, cb, cw) = (
        col("path")?,
        col("top")?,
        col("class")?,
        col("sha256")?,
        col("bytes")?,
        col("words")?,
    );
    let mut out = Vec::new();
    for (i, ln) in lines.enumerate() {
        if ln.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = ln.split('\t').collect();
        if f.len() <= cw.max(cb) {
            return Err(format!(
                "{} line {}: {} columns, too few",
                manifest.display(),
                i + 2,
                f.len()
            ));
        }
        out.push(Row {
            path: f[cp].to_string(),
            top: f[ct].to_string(),
            class: f[cc].to_string(),
            sha256: f[cs].to_string(),
            bytes: f[cb].parse().unwrap_or(0),
            words: f[cw].parse().unwrap_or(0),
            words_raw: f[cw].to_string(),
        });
    }
    Ok(out)
}

/// (indexable rows, how many raw/derived rows were discarded). The
/// denominator travels with the selection, per the standing rule.
pub fn indexable(rows: Vec<Row>) -> (Vec<Row>, usize) {
    let mut take = Vec::new();
    let mut skipped = 0usize;
    for r in rows {
        let text = !r.words_raw.is_empty();
        if r.class == "raw" && text {
            take.push(r);
        } else if r.class == "derived" && r.top == "empgens_chunks" {
            take.push(r);
        } else if r.class == "raw" || r.class == "derived" {
            skipped += 1;
        }
    }
    (take, skipped)
}

pub struct BuildReport {
    pub documents: usize,
    pub spans: usize,
    pub skipped: usize,
    pub not_on_disk: Vec<String>,
    pub hash_differs_from_manifest: usize,
}

pub fn db_path(brain_root: &Path) -> PathBuf {
    brain_root.join(".index").join("engine.db")
}

pub fn tantivy_path(brain_root: &Path) -> PathBuf {
    brain_root.join(".index").join("tantivy")
}

pub fn schema() -> (Schema, tantivy::schema::Field, tantivy::schema::Field) {
    let mut sb = Schema::builder();
    let f_text = sb.add_text_field("text", TEXT);
    let f_id = sb.add_u64_field("span_id", STORED | INDEXED);
    let s = sb.build();
    (s, f_text, f_id)
}

pub fn build(brain_root: &Path) -> Result<BuildReport, String> {
    let src = brain_root.join("_sources");
    let rows = manifest_rows(&src.join("MANIFEST.tsv"))?;
    let total = rows.len();
    let (take, skipped) = indexable(rows);
    println!("  MANIFEST.tsv: {} of {total} rows are indexable", take.len());

    let idx_dir = brain_root.join(".index");
    std::fs::create_dir_all(&idx_dir).map_err(|e| e.to_string())?;
    let db_file = db_path(brain_root);
    let _ = std::fs::remove_file(&db_file);
    let tdir = tantivy_path(brain_root);
    let _ = std::fs::remove_dir_all(&tdir);
    std::fs::create_dir_all(&tdir).map_err(|e| e.to_string())?;

    let db = rusqlite::Connection::open(&db_file).map_err(|e| e.to_string())?;
    db.execute_batch(
        "PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF;
         CREATE TABLE documents(
             path TEXT PRIMARY KEY, top TEXT, class TEXT,
             sha256 TEXT, bytes INT, words INT, nspans INT,
             manifest_sha256 TEXT);
         CREATE TABLE spans(
             span_id INTEGER PRIMARY KEY, path TEXT, start_char INT,
             end_char INT, start_line INT, end_line INT, text TEXT);",
    )
    .map_err(|e| e.to_string())?;

    let (sch, f_text, f_id) = schema();
    let index = tantivy::Index::create_in_dir(&tdir, sch).map_err(|e| e.to_string())?;
    let mut writer: tantivy::IndexWriter = index.writer(50_000_000).map_err(|e| e.to_string())?;

    let mut rep = BuildReport {
        documents: 0,
        spans: 0,
        skipped,
        not_on_disk: Vec::new(),
        hash_differs_from_manifest: 0,
    };
    let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
    let mut span_id: i64 = 0;
    let ntake = take.len();
    for r in &take {
        let p = src.join(r.path.replace('/', std::path::MAIN_SEPARATOR_STR));
        let Ok(bytes) = std::fs::read(&p) else {
            rep.not_on_disk.push(r.path.clone());
            continue;
        };
        // THE HASH STORED IS THE ONE COMPUTED FROM THE BYTES ACTUALLY READ,
        // not the manifest's. verify then proves "the index matches disk",
        // which is what the spec asks of this layer. The manifest's own hash
        // is kept beside it so the two can be compared and any divergence
        // named - see verify.rs, which diagnoses the line-ending case rather
        // than reporting it as corruption.
        let sha = format!("{:x}", Sha256::digest(&bytes));
        if sha != r.sha256 {
            rep.hash_differs_from_manifest += 1;
        }
        let sp = spans_of(&read_text(&bytes));
        tx.execute(
            "INSERT INTO documents VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            rusqlite::params![
                r.path,
                r.top,
                r.class,
                sha,
                r.bytes as i64,
                r.words as i64,
                sp.len() as i64,
                r.sha256
            ],
        )
        .map_err(|e| format!("{}: {e}", r.path))?;
        for (s, e, l0, l1, t) in &sp {
            span_id += 1;
            tx.execute(
                "INSERT INTO spans VALUES (?1,?2,?3,?4,?5,?6,?7)",
                rusqlite::params![span_id, r.path, *s as i64, *e as i64, *l0 as i64, *l1 as i64, t],
            )
            .map_err(|e| format!("{}: {e}", r.path))?;
            let mut doc = tantivy::TantivyDocument::default();
            doc.add_text(f_text, t);
            doc.add_u64(f_id, span_id as u64);
            writer.add_document(doc).map_err(|e| e.to_string())?;
        }
        rep.documents += 1;
        rep.spans += sp.len();
        if rep.documents % 200 == 0 {
            println!("    {}/{ntake} documents, {} spans", rep.documents, rep.spans);
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    writer.commit().map_err(|e| e.to_string())?;
    for p in &rep.not_on_disk {
        println!("  IN MANIFEST, NOT ON DISK: {}", fold(p));
    }
    Ok(rep)
}

/// A span row read back out of SQLite, for trace.
pub struct SpanRow {
    pub path: String,
    pub start_char: i64,
    pub end_char: i64,
    pub start_line: i64,
    pub end_line: i64,
    pub text: String,
}

pub fn span_by_id(db: &rusqlite::Connection, id: u64) -> Result<SpanRow, String> {
    db.query_row(
        "SELECT path, start_char, end_char, start_line, end_line, text
         FROM spans WHERE span_id = ?1",
        [id as i64],
        |r| {
            Ok(SpanRow {
                path: r.get(0)?,
                start_char: r.get(1)?,
                end_char: r.get(2)?,
                start_line: r.get(3)?,
                end_line: r.get(4)?,
                text: r.get(5)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

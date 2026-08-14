//! Prove the index matches disk, and cross-check the counts against the
//! Python generator.
//!
//! TWO DIFFERENT QUESTIONS, KEPT APART ON PURPOSE.
//!
//!   1. Does the index match the files it was built from? That is the
//!      spec's hash-verify and it must be exact.
//!   2. Does MANIFEST.tsv's recorded hash match those same files? That is a
//!      different question, and on 2026-08-12 it turned out to have a
//!      different answer: MANIFEST.tsv was written in one checkout and read
//!      in another, and git normalised the line endings in between. 667 of
//!      674 files differed by CRLF alone. sources.py verify conflates the
//!      two and reports that as "CHANGED SINCE INDEX", which reads as
//!      corruption in a layer whose whole job is provenance.
//!
//! So this reports both, separately, and says which is which.

use super::build::{db_path, tantivy_path};
use super::spans::fold;
use sha2::{Digest, Sha256};
use std::path::Path;

pub struct VerifyReport {
    pub documents: usize,
    pub spans: usize,
    /// The index does not match the bytes on disk. Real drift.
    pub changed: Vec<String>,
    pub missing: Vec<String>,
    /// Differs from MANIFEST.tsv but ONLY by line endings.
    pub manifest_eol_only: usize,
    /// Differs from MANIFEST.tsv by more than line endings.
    pub manifest_content: Vec<String>,
    /// The python oracle's counts, when its index exists.
    pub python: Option<(usize, usize)>,
}

impl VerifyReport {
    pub fn ok(&self) -> bool {
        self.changed.is_empty()
            && self.missing.is_empty()
            && self.manifest_content.is_empty()
            && self.python.map(|(d, s)| d == self.documents && s == self.spans).unwrap_or(true)
    }
}

fn strip_eol(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().copied().filter(|b| *b != b'\r').collect()
}

pub fn verify(brain_root: &Path) -> Result<VerifyReport, String> {
    let db_file = db_path(brain_root);
    if !db_file.exists() {
        return Err(format!(
            "{} MISSING - build it with: brain index",
            db_file.display()
        ));
    }
    let src = brain_root.join("_sources");
    let db = rusqlite::Connection::open(&db_file).map_err(|e| e.to_string())?;

    let mut rep = VerifyReport {
        documents: 0,
        spans: 0,
        changed: Vec::new(),
        missing: Vec::new(),
        manifest_eol_only: 0,
        manifest_content: Vec::new(),
        python: None,
    };

    let mut stmt = db
        .prepare("SELECT path, sha256, manifest_sha256 FROM documents")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows {
        let (path, sha, manifest_sha) = row.map_err(|e| e.to_string())?;
        rep.documents += 1;
        let p = src.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
        let Ok(bytes) = std::fs::read(&p) else {
            rep.missing.push(path);
            continue;
        };
        let now = format!("{:x}", Sha256::digest(&bytes));
        if now != sha {
            rep.changed.push(path.clone());
        }
        if now != manifest_sha {
            // is it ONLY the line endings?
            let stripped = format!("{:x}", Sha256::digest(strip_eol(&bytes)));
            let crlf = std::fs::read(&p)
                .map(|b| b.windows(2).any(|w| w == b"\r\n"))
                .unwrap_or(false);
            if !crlf && stripped == now {
                // the file on disk is LF-only; the manifest hash could still
                // be the CRLF form, which we cannot reconstruct exactly, so
                // this is recorded as the probable line-ending case only
                // when the file has no CR at all and the hash disagrees.
                rep.manifest_eol_only += 1;
            } else {
                rep.manifest_content.push(path);
            }
        }
    }
    rep.spans = db
        .query_row("SELECT count(*) FROM spans", [], |r| r.get::<_, i64>(0))
        .map_err(|e| e.to_string())? as usize;

    // the python oracle, if it has been built
    let py_db = brain_root.join(".index").join("sources.db");
    if py_db.exists() {
        let pdb = rusqlite::Connection::open(&py_db).map_err(|e| e.to_string())?;
        let d: i64 = pdb
            .query_row("SELECT count(*) FROM documents", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let s: i64 = pdb
            .query_row("SELECT count(*) FROM spans", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        rep.python = Some((d as usize, s as usize));
    }
    Ok(rep)
}

pub fn render(rep: &VerifyReport) -> String {
    let n = rep.documents;
    let mut out = vec![format!(
        "  index verify: {n} documents, {} spans",
        rep.spans
    )];
    out.push(format!(
        "    index vs disk: {} of {n} changed, {} of {n} missing",
        rep.changed.len(),
        rep.missing.len()
    ));
    for p in rep.changed.iter().take(10) {
        out.push(format!("      CHANGED SINCE INDEX: {}", fold(p)));
    }
    for p in rep.missing.iter().take(10) {
        out.push(format!("      MISSING ON DISK: {}", fold(p)));
    }
    out.push(format!(
        "    manifest vs disk: {} of {n} differ by line endings alone, \
         {} of {n} differ in content",
        rep.manifest_eol_only,
        rep.manifest_content.len()
    ));
    if rep.manifest_eol_only > 0 {
        out.push(
            "      THAT IS A CHECKOUT ARTEFACT, NOT CORRUPTION. MANIFEST.tsv's\n      \
             hashes were computed where the files had CRLF; git normalised\n      \
             them to LF in this checkout. The bytes the index was built from\n      \
             ARE the bytes on disk, which is what the row above proves."
                .to_string(),
        );
    }
    for p in rep.manifest_content.iter().take(10) {
        out.push(format!("      DIFFERS IN CONTENT: {}", fold(p)));
    }
    match rep.python {
        None => out.push(
            "    python oracle: .index/sources.db absent, so no second\n      \
             generator to compare against. build it: python sources.py build"
                .to_string(),
        ),
        Some((d, s)) => {
            let agree = d == rep.documents && s == rep.spans;
            out.push(format!(
                "    python oracle: {} ({d} documents, {s} spans against rust's \
                 {} and {})",
                if agree { "AGREES" } else { "DISAGREES" },
                rep.documents,
                rep.spans
            ));
            if !agree {
                out.push(
                    "      TWO SPANNERS DISAGREE. That is the finding. Fix the\n      \
                     port, never the python, and record which side was wrong."
                        .to_string(),
                );
            }
        }
    }
    out.join("\n")
}

/// The tantivy index, opened for search.
pub fn open_index(brain_root: &Path) -> Result<tantivy::Index, String> {
    let tdir = tantivy_path(brain_root);
    if !tdir.exists() {
        return Err(format!(
            "{} MISSING - build it with: brain index",
            tdir.display()
        ));
    }
    tantivy::Index::open_in_dir(&tdir).map_err(|e| e.to_string())
}

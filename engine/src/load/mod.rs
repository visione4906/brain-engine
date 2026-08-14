//! Markdown plus YAML front matter into typed values, and every error
//! names the file it came from. A loader that fails without saying where
//! makes 471 files into one haystack.

use crate::model::case::CaseFront;
use crate::model::claim::ClaimFront;
use std::path::Path;

#[derive(Debug)]
pub struct Loaded {
    pub claims: Vec<ClaimFront>,
    /// The whole case base: practices/ plus every CLOSED case from cases/.
    pub cases: Vec<CaseFront>,
    /// How many of `cases` came from practices/. The python oracle counts
    /// that directory and only that directory, so this is the number the
    /// parity check must compare - not the length of the base, which grows
    /// every time a live case closes.
    pub from_practices: usize,
}

pub fn split_front_matter(raw: &str) -> Result<(String, String), String> {
    let norm = raw.replace("\r\n", "\n");
    let rest = norm
        .strip_prefix("---\n")
        .ok_or("no front matter fence at byte 0")?;
    let end = rest.find("\n---").ok_or("front matter never closes")?;
    Ok((rest[..end].to_string(), rest[end + 4..].to_string()))
}

pub fn load_all(brain_root: &Path) -> Result<Loaded, String> {
    let mut out = Loaded {
        claims: Vec::new(),
        cases: Vec::new(),
        from_practices: 0,
    };
    for (dir, is_claim) in [("claims", true), ("practices", false)] {
        let d = brain_root.join(dir);
        let mut names: Vec<_> = std::fs::read_dir(&d)
            .map_err(|e| format!("{}: {e}", d.display()))?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
            .map(|e| e.path())
            .collect();
        names.sort();
        for p in names {
            let raw = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            let (fm, _body) =
                split_front_matter(&raw).map_err(|e| format!("{}: {e}", p.display()))?;
            if is_claim {
                out.claims
                    .push(serde_yaml::from_str(&fm).map_err(|e| format!("{}: {e}", p.display()))?);
            } else {
                out.cases
                    .push(serde_yaml::from_str(&fm).map_err(|e| format!("{}: {e}", p.display()))?);
            }
        }
    }
    out.from_practices = out.cases.len();
    load_closed_cases(brain_root, &mut out)?;
    Ok(out)
}

/// cases/ holds live decisions. Only the CLOSED ones join the pile the
/// matcher searches - an open case has no outcome_class and nothing can
/// reason from it. A closed one enters marked `measured_by_us`, which makes
/// it better observed than almost anything in practices/.
///
/// The directory is optional: a repository that has opened no cases is not
/// a broken repository.
fn load_closed_cases(brain_root: &Path, out: &mut Loaded) -> Result<(), String> {
    let d = brain_root.join("cases");
    let Ok(rd) = std::fs::read_dir(&d) else {
        return Ok(());
    };
    let mut names: Vec<_> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .filter(|e| e.file_name().to_string_lossy().starts_with("case-"))
        .map(|e| e.path())
        .collect();
    names.sort();
    for p in names {
        let raw = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let (fm, _) = split_front_matter(&raw).map_err(|e| format!("{}: {e}", p.display()))?;
        if !fm.lines().any(|l| l.trim() == "state: closed") {
            continue;
        }
        let mut c: CaseFront =
            serde_yaml::from_str(&fm).map_err(|e| format!("{}: {e}", p.display()))?;
        c.observed = "measured_by_us".to_string();
        out.cases.push(c);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn front_matter_splits_and_tolerates_crlf() {
        let raw = "---\r\nid: x-0001\r\n---\r\nbody";
        let (fm, body) = split_front_matter(raw).unwrap();
        assert!(fm.contains("id: x-0001"));
        assert_eq!(body.trim(), "body");
    }

    #[test]
    fn a_bad_file_error_names_the_file() {
        let err = load_all(&fixture("bad_root")).unwrap_err();
        assert!(err.contains("bad-0001"), "error did not name the file: {err}");
    }

    #[test]
    fn a_good_root_loads_one_of_each() {
        let l = load_all(&fixture("good_root")).unwrap();
        assert_eq!(l.claims.len(), 1);
        assert_eq!(l.cases.len(), 1);
        assert_eq!(l.cases[0].supports_claims, vec!["fix-0001".to_string()]);
    }
}

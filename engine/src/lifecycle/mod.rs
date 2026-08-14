//! A decision is a CASE WITH NO OUTCOME YET (spec 3). That is what makes
//! this one system rather than six features: one record moves through the
//! stages and a closed case rejoins the pile the matcher searches.
//!
//! GIT IS THE CLOCK. `close` refuses to score a case whose expectation is
//! not already in a prior commit. predictions.py's rule, generalised, with
//! git as the proof rather than a timestamp field anyone can write.

use crate::model::situation::Situation;
use std::path::Path;

/// The next free case id in a directory, zero-padded to four.
pub fn next_id(cases_dir: &Path) -> String {
    let mut max = 0u32;
    if let Ok(rd) = std::fs::read_dir(cases_dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(rest) = name.strip_prefix("case-") {
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(n) = digits.parse::<u32>() {
                    max = max.max(n);
                }
            }
        }
    }
    format!("case-{:04}", max + 1)
}

/// True when `needle` appears in a COMMITTED version of `file_rel`.
/// Working-tree text does not count: that is the whole point.
pub fn expectation_committed(root: &Path, file_rel: &str, needle: &str) -> Result<bool, String> {
    // A repository with no commits at all has no history to search, and
    // `git log` treats that as fatal rather than empty. It is not an error
    // here: no commits means the expectation is definitionally not in one.
    // Anything else git complains about IS an error and propagates.
    let head = std::process::Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", "HEAD"])
        .current_dir(root)
        .output()
        .map_err(|e| e.to_string())?;
    if head.stdout.is_empty() {
        return Ok(false);
    }
    let out = std::process::Command::new("git")
        .args(["log", "--format=%H", "-S", needle, "--", file_rel])
        .current_dir(root)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(!out.stdout.is_empty())
}

/// YYYY-MM-DD in UTC. No date crate: the dependency list is closed, and
/// this is Howard Hinnant's civil_from_days, which is twenty lines.
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Shape-check a date. No regex crate: split on '-' and count digits.
pub fn valid_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 3 {
        return false;
    }
    let widths = [4usize, 2, 2];
    parts
        .iter()
        .zip(widths)
        .all(|(p, w)| p.len() == w && p.chars().all(|c| c.is_ascii_digit()))
}

pub fn slug(question: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for c in question.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let s = out.trim_matches('-').to_string();
    if s.is_empty() {
        "untitled".to_string()
    } else {
        s
    }
}

pub fn write_open_case(
    cases_dir: &Path,
    id: &str,
    s: &Situation,
    question: &str,
) -> Result<std::path::PathBuf, String> {
    if !question.is_ascii() {
        return Err("the question must be ASCII - this repository is ASCII only".to_string());
    }
    std::fs::create_dir_all(cases_dir).map_err(|e| format!("{}: {e}", cases_dir.display()))?;
    let path = cases_dir.join(format!("{id}-{}.md", slug(question)));
    if path.exists() {
        return Err(format!("{} already exists; refusing to overwrite", path.display()));
    }
    let tried: Vec<&str> = s.already_tried.iter().map(|t| t.wire()).collect();
    let body = format!(
        "---\n\
         id: {id}\n\
         state: open\n\
         opened: {}\n\
         question: >-\n  {}\n\
         stage: {}\n\
         binding_constraint: {}\n\
         cash_position: {}\n\
         channel: {}\n\
         headcount: {}\n\
         already_tried: [{}]\n\
         ---\n\
         \n\
         ## The decision\n\
         \n\
         Opened with a situation and a question and nothing else. No outcome\n\
         exists yet, which is why this record lives in cases/ and not in\n\
         practices/ - see the README beside it.\n\
         \n\
         Next: brain match, brain propose, then brain expect. The expectation\n\
         has to be committed before anything happens, or close will refuse it.\n",
        today(),
        question,
        s.stage.wire(),
        s.binding_constraint.wire(),
        s.cash_position.wire(),
        s.channel.wire(),
        s.headcount.wire(),
        tried.join(", "),
    );
    std::fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Rewrite only the front-matter keys this function owns; the body and every
/// other key are left exactly as they were.
pub fn set_front_matter_fields(path: &Path, pairs: &[(&str, String)]) -> Result<(), String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (fm, body) = crate::load::split_front_matter(&raw)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lines: Vec<String> = fm.lines().map(String::from).collect();
    for (key, value) in pairs {
        let prefix = format!("{key}:");
        match lines.iter().position(|l| l.starts_with(&prefix)) {
            Some(i) => lines[i] = format!("{key}: {value}"),
            None => lines.push(format!("{key}: {value}")),
        }
    }
    std::fs::write(path, format!("---\n{}\n---{}", lines.join("\n"), body))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The refusal `close` makes when the expectation is not yet history.
pub const NOT_COMMITTED: &str =
    "expectation not found in any prior commit - commit the case file first";

/// SCORING IS PER CASE (spec 10). A verdict and free text, and no aggregate
/// statistic anywhere: at twelve to twenty-four decisions a year there is no
/// useful calibration for years, and a Brier score over a sample that does
/// not exist is a number that lies.
pub fn close_case(
    repo_root: &Path,
    cases_dir: &Path,
    id: &str,
    outcome: &str,
    verdict: &str,
    action_type: crate::model::situation::ActionType,
) -> Result<std::path::PathBuf, String> {
    if !matches!(verdict, "hit" | "miss" | "partial") {
        return Err(format!("verdict {verdict:?} is not hit, miss or partial"));
    }
    if !outcome.is_ascii() {
        return Err("the outcome must be ASCII".to_string());
    }
    let path = find_case(cases_dir, id)?;
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (fm, _) = crate::load::split_front_matter(&raw).map_err(|e| format!("{}: {e}", path.display()))?;

    let field = |key: &str| -> Option<String> {
        fm.lines()
            .find(|l| l.starts_with(&format!("{key}:")))
            .map(|l| l[key.len() + 1..].trim().to_string())
    };

    let state = field("state").unwrap_or_default();
    if !matches!(state.as_str(), "expected" | "acted") {
        return Err(format!(
            "state is {state:?}; close only scores a case that is expected or acted"
        ));
    }
    // the expectation text is a folded block: take the line after the key
    let exp_line = fm
        .lines()
        .position(|l| l.starts_with("expectation:"))
        .ok_or("expectation field absent; there is nothing to score against")?;
    let needle = fm
        .lines()
        .nth(exp_line + 1)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("expectation field is empty; a blank expectation scores nothing")?
        .to_string();

    // canonicalise both ends: the caller builds paths with ".." segments and
    // strip_prefix is textual, not logical
    let abs_path = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let abs_root = repo_root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", repo_root.display()))?;
    let rel = abs_path
        .strip_prefix(&abs_root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .map_err(|_| {
            format!(
                "{} is not under {}",
                abs_path.display(),
                abs_root.display()
            )
        })?;
    if !expectation_committed(repo_root, &rel, &needle)? {
        return Err(NOT_COMMITTED.to_string());
    }

    // A CLOSED CASE HAS TO BE A CASE. The matcher loads it as a CaseFront,
    // which needs practice, asserted_by and outcome_class - none of which an
    // open case carries. The plan does not say where they come from, so it is
    // written down here rather than left to fail at load:
    //   practice      the action that was actually taken, which is
    //                 proposed_action if one was recorded and the question
    //                 otherwise. The file says which it was.
    //   outcome_class hit -> worked, miss -> failed, partial -> mixed.
    //                 THIS IS THE VERDICT ON THE EXPECTATION, and it is being
    //                 reused as the verdict on the action. They are not the
    //                 same thing: an expectation can be right about an action
    //                 that failed. It is done this way because the matcher
    //                 needs an outcome_class and the case has exactly one
    //                 measured judgement in it.
    //   asserted_by   this estate. No business name appears in the engine.
    //   action_type   NOT derived - STATED by the closer via --action,
    //                 because the person closing just did the thing and is
    //                 the only party who can type it honestly. There is no
    //                 not_stated on this field on purpose (situation_types
    //                 .py), so close refuses to guess and refuses to omit.
    let practice = field("proposed_action")
        .filter(|s| !s.is_empty() && s != ">-")
        .or_else(|| {
            fm.lines()
                .position(|l| l.starts_with("question:"))
                .and_then(|i| fm.lines().nth(i + 1))
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_else(|| format!("case {id}"));
    let outcome_class = match verdict {
        "hit" => "worked",
        "miss" => "failed",
        _ => "mixed",
    };

    set_front_matter_fields(
        &path,
        &[
            ("state", "closed".to_string()),
            ("outcome", format!(">-\n  {outcome}")),
            ("verdict", verdict.to_string()),
            ("closed", today()),
            ("observed", "measured_by_us".to_string()),
            ("practice", format!(">-\n  {practice}")),
            ("asserted_by", "this estate".to_string()),
            ("outcome_class", outcome_class.to_string()),
            ("action_type", action_type.wire().to_string()),
        ],
    )?;
    Ok(path)
}

/// Find a case file by its id.
pub fn find_case(cases_dir: &Path, id: &str) -> Result<std::path::PathBuf, String> {
    let rd = std::fs::read_dir(cases_dir).map_err(|e| format!("{}: {e}", cases_dir.display()))?;
    for e in rd.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with(&format!("{id}-")) && name.ends_with(".md") {
            return Ok(e.path());
        }
    }
    Err(format!("no case {id} in {}", cases_dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn scratch_repo(name: &str) -> std::path::PathBuf {
        let d = scratch(name);
        git(&d, &["init", "-q"]);
        git(&d, &["config", "user.name", "Test"]);
        git(&d, &["config", "user.email", "test@example.invalid"]);
        d
    }

    #[test]
    fn next_id_starts_at_one_and_counts_on() {
        let d = scratch("brain_t8_ids");
        assert_eq!(next_id(&d), "case-0001");
        std::fs::write(d.join("case-0001-a.md"), "x").unwrap();
        std::fs::write(d.join("case-0002-b.md"), "x").unwrap();
        assert_eq!(next_id(&d), "case-0003");
    }

    #[test]
    fn git_gate_sees_committed_text_and_not_working_tree_text() {
        let dir = scratch_repo("brain_t8_git");
        std::fs::write(dir.join("c.md"), "expectation: replies within a week").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "x"]);
        assert!(expectation_committed(&dir, "c.md", "replies within a week").unwrap());
        std::fs::write(dir.join("c.md"), "expectation: replies never").unwrap();
        assert!(!expectation_committed(&dir, "c.md", "replies never").unwrap());
    }

    #[test]
    fn dates_are_shape_checked() {
        assert!(valid_date("2026-08-12"));
        assert!(!valid_date("2026-8-12"));
        assert!(!valid_date("12-08-2026"));
        assert!(!valid_date("2026-08-1x"));
        assert!(!valid_date(""));
        assert!(valid_date(&today()));
    }

    /// Build a scratch repo shaped like brain/: cases/, practices/, claims/.
    fn brain_shaped_repo(name: &str) -> std::path::PathBuf {
        let d = scratch_repo(name);
        for sub in ["cases", "practices", "claims"] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
        }
        d
    }

    fn expected_case(dir: &Path, expectation: &str) -> std::path::PathBuf {
        let p = dir.join("cases").join("case-0001-a-rehearsal.md");
        std::fs::write(
            &p,
            format!(
                "---\nid: case-0001\nstate: expected\nopened: 2026-08-12\n\
                 question: >-\n  a rehearsal\nstage: pre_revenue\n\
                 binding_constraint: cash\ncash_position: constrained\n\
                 channel: not_stated\nheadcount: solo\nalready_tried: []\n\
                 expectation: >-\n  {expectation}\nexpect_by: 2026-08-20\n\
                 ---\n\nbody stays untouched\n"
            ),
        )
        .unwrap();
        p
    }

    #[test]
    fn close_refuses_an_expectation_that_was_never_committed() {
        let d = brain_shaped_repo("brain_t10_uncommitted");
        expected_case(&d, "the supplier answers within a week");
        let err = close_case(
            &d,
            &d.join("cases"),
            "case-0001",
            "they answered",
            "hit",
            crate::model::situation::ActionType::TestFirst,
        )
        .unwrap_err();
        assert_eq!(err, NOT_COMMITTED);
    }

    #[test]
    fn close_scores_once_the_expectation_is_history() {
        let d = brain_shaped_repo("brain_t10_committed");
        expected_case(&d, "the supplier answers within a week");
        git(&d, &["add", "."]);
        git(&d, &["commit", "-q", "-m", "the expectation, before the outcome"]);
        let p = close_case(
            &d,
            &d.join("cases"),
            "case-0001",
            "they answered on the fourth day",
            "hit",
            crate::model::situation::ActionType::TestFirst,
        )
        .unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("state: closed"));
        assert!(text.contains("verdict: hit"));
        assert!(text.contains("action_type: test_first"));
        assert!(text.contains("they answered on the fourth day"));
        assert!(text.contains("observed: measured_by_us"));
        assert!(text.contains("body stays untouched"), "the body was rewritten");
    }

    #[test]
    fn a_closed_case_joins_the_case_base() {
        let d = brain_shaped_repo("brain_t10_loads");
        expected_case(&d, "the supplier answers within a week");
        git(&d, &["add", "."]);
        git(&d, &["commit", "-q", "-m", "x"]);
        close_case(
            &d,
            &d.join("cases"),
            "case-0001",
            "they answered",
            "hit",
            crate::model::situation::ActionType::TestFirst,
        )
        .unwrap();
        let loaded = crate::load::load_all(&d).unwrap();
        assert_eq!(loaded.cases.len(), 1, "the closed case did not load");
        assert_eq!(loaded.cases[0].id, "case-0001");
        assert_eq!(loaded.cases[0].observed, "measured_by_us");
    }

    #[test]
    fn an_open_case_is_invisible_to_the_case_base() {
        let d = brain_shaped_repo("brain_t10_open_invisible");
        let p = d.join("cases").join("case-0002-still-open.md");
        std::fs::write(
            &p,
            "---\nid: case-0002\nstate: open\nopened: 2026-08-12\n\
             question: >-\n  still open\nstage: pre_revenue\n\
             binding_constraint: cash\ncash_position: constrained\n\
             channel: not_stated\nheadcount: solo\nalready_tried: []\n---\n\nbody\n",
        )
        .unwrap();
        let loaded = crate::load::load_all(&d).unwrap();
        assert!(loaded.cases.is_empty(), "an open case reached the matcher");
    }

    #[test]
    fn today_is_a_plausible_date() {
        let t = today();
        let y: u32 = t[..4].parse().unwrap();
        assert!((2020..2100).contains(&y), "today() said {t}");
    }
}

//! The typed edges, and the one question the collection could never ask:
//! given all the disagreements, which claims can be stood on.
//!
//! The answer is Dung's GROUNDED extension (PRIOR_ART section 2): the
//! sceptical one, unique for any framework, and a fixpoint loop at this
//! size. The credulous answer needs a SAT solver and is not taken.
//!
//! Only CONTRADICTS and UNDERCUTS attack. The other four relate without
//! attacking and take no part in this.

use crate::model::relation::{Edge, RelationType};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub struct Graph {
    pub edges: Vec<Edge>,
    pub contested: HashSet<String>,
}

/// The unique grounded extension of a Dung framework, by fixpoint:
/// accept everything whose every attacker is already defeated; repeat.
/// Cheap at this size (spec: "the graph is a hash map and a fixpoint loop").
pub fn grounded(node_ids: &[&str], attacks: &[(&str, &str)]) -> HashSet<String> {
    let mut attackers: HashMap<&str, Vec<&str>> = HashMap::new();
    for (s, t) in attacks {
        attackers.entry(t).or_default().push(s);
    }
    let mut inn: HashSet<&str> = HashSet::new();
    let mut out: HashSet<&str> = HashSet::new();
    loop {
        let mut changed = false;
        for id in node_ids {
            if inn.contains(id) || out.contains(id) {
                continue;
            }
            let atk = attackers.get(id).map(Vec::as_slice).unwrap_or(&[]);
            if atk.iter().all(|a| out.contains(a)) {
                inn.insert(id);
                changed = true;
            } else if atk.iter().any(|a| inn.contains(a)) {
                out.insert(id);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    inn.into_iter().map(String::from).collect()
}

/// Reads the artifact python/export_edges.py writes. A row that is not
/// four columns, or whose type is not one of the six, stops the load and
/// names the line: a malformed edge list that half-loads is worse than one
/// that refuses.
pub fn load_edges(path: &Path) -> Result<Vec<Edge>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let lineno = i + 1;
        if lineno == 1 || line.trim().is_empty() {
            continue; // header, and any trailing blank
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 4 {
            return Err(format!(
                "{} line {lineno}: {} columns, expected 4 (src, label, type, tgt)",
                path.display(),
                cols.len()
            ));
        }
        let rtype: RelationType = serde_yaml::from_str(cols[2])
            .map_err(|e| format!("{} line {lineno}: type {:?}: {e}", path.display(), cols[2]))?;
        out.push(Edge {
            src: cols[0].to_string(),
            label: cols[1].to_string(),
            rtype,
            tgt: cols[3].to_string(),
        });
    }
    Ok(out)
}

impl Graph {
    /// node_ids is EVERY node in the collection, not only the ones an edge
    /// touches. A node nothing attacks is grounded trivially, and the
    /// denominator printed downstream has to be the whole collection or the
    /// contested fraction reads as bigger than it is.
    pub fn build(edges: Vec<Edge>, node_ids: &[String]) -> Graph {
        let attacks: Vec<(&str, &str)> = edges
            .iter()
            .filter(|e| e.rtype.is_attack())
            .map(|e| (e.src.as_str(), e.tgt.as_str()))
            .collect();
        let ids: Vec<&str> = node_ids.iter().map(String::as_str).collect();
        let g = grounded(&ids, &attacks);
        let attacked: HashSet<&str> = attacks.iter().map(|(_, t)| *t).collect();
        let contested = attacked
            .into_iter()
            .filter(|t| !g.contains(*t))
            .map(String::from)
            .collect();
        Graph { edges, contested }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grounded_of_a_chain() {
        let ids = ["a", "b", "c"];
        let attacks = [("a", "b"), ("b", "c")];
        let g = grounded(&ids, &attacks);
        assert!(g.contains("a") && g.contains("c") && !g.contains("b"));
    }

    #[test]
    fn mutual_attack_leaves_both_out() {
        let ids = ["a", "b"];
        let attacks = [("a", "b"), ("b", "a")];
        let g = grounded(&ids, &attacks);
        assert!(g.is_empty());
    }

    #[test]
    fn a_tsv_row_with_the_wrong_column_count_names_its_line() {
        let dir = std::env::temp_dir().join("brain_t4_edges");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("bad.tsv");
        std::fs::write(
            &p,
            "src\tlabel\ttype\ttgt\nacq-0001\tBOUNDS\tBOUNDS\tacq-0002\nacq-0003\tBOUNDS\n",
        )
        .unwrap();
        let err = load_edges(&p).unwrap_err();
        assert!(err.contains("line 3"), "error did not name the line: {err}");
    }

    #[test]
    fn an_unknown_type_is_refused_by_name() {
        let dir = std::env::temp_dir().join("brain_t4_edges");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("unknown.tsv");
        std::fs::write(
            &p,
            "src\tlabel\ttype\ttgt\nacq-0001\tSHARPENS\tREFINES\tacq-0002\n",
        )
        .unwrap();
        let err = load_edges(&p).unwrap_err();
        assert!(err.contains("REFINES"), "error did not name the type: {err}");
    }

    #[test]
    fn contested_is_attacked_and_not_grounded() {
        let e = |s: &str, t: &str, r: RelationType| Edge {
            src: s.to_string(),
            label: "TEST".to_string(),
            rtype: r,
            tgt: t.to_string(),
        };
        // a attacks b, b attacks c, and d is merely COMPLETES-linked to a.
        let edges = vec![
            e("a", "b", RelationType::CONTRADICTS),
            e("b", "c", RelationType::UNDERCUTS),
            e("d", "a", RelationType::COMPLETES),
        ];
        let ids: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        let g = Graph::build(edges, &ids);
        assert_eq!(g.contested, HashSet::from(["b".to_string()]));
    }
}

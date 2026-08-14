mod assist;
mod check;
mod graph;
mod load;
mod holdout;
mod index;
mod lifecycle;
mod matching;
mod model;
mod propose;
mod stop;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("check") => cmd_check(),
        Some("match") => cmd_match(&args[1..]),
        Some("propose") => cmd_propose(&args[1..]),
        Some("open") => cmd_open(&args[1..]),
        Some("expect") => cmd_expect(&args[1..]),
        Some("close") => cmd_close(&args[1..]),
        Some("holdout") => cmd_holdout(),
        Some("index") => cmd_index(&args[1..]),
        Some("sources") => cmd_sources(&args[1..]),
        _ => {
            eprintln!(
                "brain: check | match | open | expect   (more commands land per task)\n\
                 \n\
                 brain match   stage=pre_revenue constraint=cash cash=constrained \\\n\
                 \x20             channel=not_stated headcount=solo tried=\n\
                 brain propose <the same axes>\n\
                 brain open   <the same axes> --question \"<text>\"\n\
                 brain expect <case-id> --by YYYY-MM-DD \"<what should follow>\"\n\
                 brain close  <case-id> --outcome \"<what happened>\" --verdict hit|miss|partial --action <type>\n\
                 brain holdout                 the fifteen-failures baseline\n\
                 brain index [--verify]        build the source index / prove it\n\
                 brain sources trace <claim-id>  ranked candidate spans\n\
                 \n\
                 every axis may be omitted; an omitted axis is not_stated, and\n\
                 not_stated scores nothing in either direction."
            );
            2
        }
    };
    std::process::exit(code);
}

fn cmd_check() -> i32 {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let lock = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock");
    let mut failed = false;
    let py = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("situation_types.py");
    for (name, r) in [
        ("agnosticism", check::agnosticism(&src)),
        ("no-http", check::no_http(&lock)),
        ("vocab parity", check::vocab_parity(&py)),
        ("opposes parity", check::opposes_parity(&py)),
        (
            "stop-list parity",
            check::stop_list_parity(
                &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("..")
                    .join("trace_provenance.py"),
            ),
        ),
    ] {
        match r {
            Ok(()) => println!("  {name}: ok"),
            Err(e) => {
                println!("  {name}: FAIL\n{e}");
                failed = true;
            }
        }
    }

    // counts parity: two generators, one answer, or a loud failure
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut node_ids: Vec<String> = Vec::new();
    match load::load_all(&root) {
        Err(e) => {
            println!("  load: FAIL\n{e}");
            failed = true;
        }
        Ok(l) => {
            node_ids.extend(l.claims.iter().map(|c| c.id.clone()));
            node_ids.extend(l.cases.iter().map(|c| c.id.clone()));
            print_axis_distribution(&l.cases);
            let closed = l.cases.len() - l.from_practices;
            if closed > 0 {
                println!(
                    "  cases/: {closed} closed live cases joined the base, \
                     which is now {} (practices/ holds {})",
                    l.cases.len(),
                    l.from_practices
                );
            }
            // the oracle counts practices/ and only practices/, so the
            // parity comparison uses that number and not the whole base
            let (rc, rp) = (l.claims.len() as u64, l.from_practices as u64);
            match counts_live(&root) {
                Err(e) => {
                    println!("  counts: FAIL cannot read the oracle: {e}");
                    failed = true;
                }
                Ok((oc, op)) => {
                    if (rc, rp) == (oc, op) {
                        println!(
                            "  counts: ok ({rc} claims, {rp} practices, \
                             {} nodes, both generators)",
                            rc + rp
                        );
                    } else {
                        println!(
                            "  counts: FAIL rust {rc}/{rp} vs counts_live {oc}/{op} \
                             - run python audit_brain.py and diff"
                        );
                        failed = true;
                    }
                }
            }
        }
    }

    // the typed edges, and what survives the disagreements
    let edges_tsv = root.join(".index").join("edges.tsv");
    if !edges_tsv.exists() {
        println!("  edges: MISSING - run python export_edges.py");
        failed = true;
    } else {
        match graph::load_edges(&edges_tsv) {
            Err(e) => {
                println!("  edges: FAIL\n{e}");
                failed = true;
            }
            Ok(edges) => {
                let n = edges.len();
                let attacks = edges.iter().filter(|e| e.rtype.is_attack()).count();
                let g = graph::Graph::build(edges, &node_ids);
                println!(
                    "  edges: ok ({n} typed, {attacks} of them attacks, \
                     {} contested of {} nodes)",
                    g.contested.len(),
                    node_ids.len()
                );
                // the source index, if it has been built
                if !index::build::db_path(&root).exists() {
                    println!(
                        "  index: MISSING - .index/engine.db is not built. \
                         build it: brain index"
                    );
                } else {
                    match index::verify::verify(&root) {
                        Err(e) => {
                            println!("  index: FAIL\n{e}");
                            failed = true;
                        }
                        Ok(rep) => {
                            println!("{}", index::verify::render(&rep));
                            if !rep.ok() {
                                failed = true;
                            }
                        }
                    }
                }

                // the fifteen failures, last, because it is the only section
                // that measures the engine rather than checking it
                if let Ok(l) = load::load_all(&root) {
                    let base = matching::CaseBase(l.cases);
                    let r = holdout::failures_baseline(&base, &g);
                    println!("\n{}", r.render());
                }
            }
        }
    }

    if failed {
        1
    } else {
        0
    }
}

fn brain_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Parse the six axes off `k=v` arguments. An unknown key, or a known key
/// with a value outside its vocabulary, names itself and exits 2 - the
/// serde error carries the offending value.
fn parse_situation(args: &[String]) -> Result<model::situation::Situation, String> {
    use model::situation::*;
    let mut s = Situation {
        stage: Stage::Personal,
        binding_constraint: Constraint::NotStated,
        cash_position: CashPosition::NotStated,
        channel: Channel::NotStated,
        headcount: Headcount::NotStated,
        already_tried: Vec::new(),
    };
    let mut stage_given = false;
    for a in args {
        let (k, v) = a
            .split_once('=')
            .ok_or_else(|| format!("{a:?} is not k=v"))?;
        let p = |axis: &'static str| {
            let v = v.to_string();
            move |e: serde_yaml::Error| format!("{axis}: {v:?}: {e}")
        };
        match k {
            "stage" => {
                s.stage = serde_yaml::from_str(v).map_err(p("stage"))?;
                stage_given = true;
            }
            "constraint" => s.binding_constraint = serde_yaml::from_str(v).map_err(p("constraint"))?,
            "cash" => s.cash_position = serde_yaml::from_str(v).map_err(p("cash"))?,
            "channel" => s.channel = serde_yaml::from_str(v).map_err(p("channel"))?,
            "headcount" => s.headcount = serde_yaml::from_str(v).map_err(p("headcount"))?,
            "tried" => {
                s.already_tried = v
                    .split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(|x| serde_yaml::from_str(x).map_err(p("tried")))
                    .collect::<Result<Vec<_>, _>>()?;
            }
            _ => {
                return Err(format!(
                    "unknown axis {k:?}. the six are: stage, constraint, cash, \
                     channel, headcount, tried"
                ))
            }
        }
    }
    if !stage_given {
        return Err("stage is required; it is the one axis every case states".to_string());
    }
    Ok(s)
}

fn cmd_match(args: &[String]) -> i32 {
    let s = match parse_situation(args) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("brain match: {e}");
            return 2;
        }
    };
    let root = brain_root();
    let loaded = match load::load_all(&root) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("brain match: load failed\n{e}");
            return 1;
        }
    };
    let claim_by_id: std::collections::HashMap<&str, &model::claim::ClaimFront> =
        loaded.claims.iter().map(|c| (c.id.as_str(), c)).collect();

    // the graph, if it has been exported; contested marks come from it
    let mut contested = std::collections::HashSet::new();
    let mut edges: Vec<model::relation::Edge> = Vec::new();
    let edges_tsv = root.join(".index").join("edges.tsv");
    if edges_tsv.exists() {
        if let Ok(e) = graph::load_edges(&edges_tsv) {
            let mut ids: Vec<String> = loaded.claims.iter().map(|c| c.id.clone()).collect();
            ids.extend(loaded.cases.iter().map(|c| c.id.clone()));
            let g = graph::Graph::build(e, &ids);
            contested = g.contested;
            edges = g.edges;
        }
    } else {
        println!("  NOTE: .index/edges.tsv absent, so no claim is marked contested.");
        println!("        run python export_edges.py to get the argument layer.");
    }

    let base = matching::CaseBase(loaded.cases);
    let (scored, log) = matching::match_cases(&s, &base);

    println!("\n  SURVIVORS: {} of {} cases", scored.len(), log.considered);
    println!(
        "  {:<10} {:>7}  {:>5}  {:<7}  practice",
        "case", "score", "axes", "outcome"
    );
    for sc in scored.iter().take(10) {
        let practice: String = sc.practice.chars().take(60).collect();
        println!(
            "  {:<10} {:>7.4}  {:>5}  {:<7}  {}",
            sc.id,
            sc.score,
            sc.matched_axes,
            format!("{:?}", sc.outcome).to_lowercase(),
            practice.replace('\n', " ")
        );
        for cid in claims_of(&base, &sc.id) {
            let mark = if contested.contains(cid) {
                "  CONTESTED"
            } else {
                ""
            };
            let text = claim_by_id
                .get(cid.as_str())
                .map(|c| c.claim.chars().take(70).collect::<String>())
                .unwrap_or_else(|| "(no such claim)".to_string());
            println!("      {cid}{mark}  {}", text.replace('\n', " "));
            for e in edges.iter().filter(|e| e.tgt == *cid && e.rtype.is_attack()) {
                println!("        <- {} {} argues against it", e.src, e.label);
            }
        }
    }
    if scored.len() > 10 {
        println!("  ... {} more survivors not shown", scored.len() - 10);
    }
    println!("\n{}", log.render());
    0
}

/// Load the case base and the graph together. Both commands that reason
/// need both, and neither should half-load.
fn load_base_and_graph() -> Result<(matching::CaseBase, graph::Graph), String> {
    let root = brain_root();
    let loaded = load::load_all(&root)?;
    let mut ids: Vec<String> = loaded.claims.iter().map(|c| c.id.clone()).collect();
    ids.extend(loaded.cases.iter().map(|c| c.id.clone()));
    let edges_tsv = root.join(".index").join("edges.tsv");
    let edges = if edges_tsv.exists() {
        graph::load_edges(&edges_tsv)?
    } else {
        println!("  NOTE: .index/edges.tsv absent, so nothing is marked contested.");
        println!("        run python export_edges.py to get the argument layer.");
        Vec::new()
    };
    let g = graph::Graph::build(edges, &ids);
    Ok((matching::CaseBase(loaded.cases), g))
}

fn cmd_propose(args: &[String]) -> i32 {
    let s = match parse_situation(args) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("brain propose: {e}");
            return 2;
        }
    };
    let (base, g) = match load_base_and_graph() {
        Ok(x) => x,
        Err(e) => {
            eprintln!("brain propose: {e}");
            return 1;
        }
    };
    let (p, log) = propose::propose(&s, &base, &g, &assist::NoAssist);

    println!("\n  ACTION");
    println!("    {}", p.action);
    // nothing comparable at all: only the discard log has anything to say.
    // every-comparable-failed keeps going, because the counter list and
    // the warnings ARE the answer in that case.
    if p.from_case.is_empty() && p.counter.is_empty() {
        println!("\n{}", log.render());
        return 0;
    }
    if !p.from_case.is_empty() {
        println!(
            "\n  FROM {} (outcome: {}, observed: {})",
            p.from_case,
            p.from_case_outcome
                .map(|o| format!("{o:?}").to_lowercase())
                .unwrap_or_else(|| "none".to_string()),
            p.from_case_observed
        );
        for line in wrap(&p.from_case_full, 72) {
            println!("    {line}");
        }

        if let Some(a) = &p.adaptation {
            println!("\n  ADAPTATION, shown as a step so it can be rejected");
            for line in wrap(a, 72) {
                println!("    {line}");
            }
        }
    }

    println!(
        "\n  COUNTER-CASES: {} comparable cases failed doing this, or took the \
         stated opposite - shown, not hidden",
        p.counter.len()
    );
    for c in &p.counter {
        println!(
            "    {:<10} {:>7.4}  {}",
            c.case.id,
            c.case.score,
            c.case
                .practice
                .chars()
                .take(60)
                .collect::<String>()
                .replace('\n', " ")
        );
        println!("               {}", c.why);
    }

    println!("\n  WARNINGS: {} (computed from the case base, NEVER from the ranking, so a scoring bug cannot silence them)", p.warnings.len());
    for w in &p.warnings {
        println!("    STOP: {} {}", w.case_id.to_uppercase(), w.reason);
    }

    if let Some(cs) = &p.cannot_settle {
        println!("\n  CANNOT SETTLE");
        println!("    {cs}");
    }

    if !p.via_model.is_empty() {
        println!("\n  ADDED BY THE MODEL (display only, ranked by nothing)");
        println!("    {}", p.via_model.join(", "));
    }

    println!("\n{}", log.render());

    println!("\n  EXPECTATION MATERIAL - what followed for the matched cases,");
    println!("  raw material for brain expect. NOT an expectation yet.");
    for (id, what) in &p.expectation_material {
        println!("    {id}");
        for line in wrap(what, 68) {
            println!("      {line}");
        }
    }
    0
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for w in text.split_whitespace() {
        if !cur.is_empty() && cur.len() + w.len() + 1 > width {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn cases_dir() -> std::path::PathBuf {
    brain_root().join("cases")
}

fn cmd_open(args: &[String]) -> i32 {
    let mut question = None;
    let mut axes: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--question" {
            match it.next() {
                Some(q) => question = Some(q.clone()),
                None => {
                    eprintln!("brain open: --question needs text after it");
                    return 2;
                }
            }
        } else {
            axes.push(a.clone());
        }
    }
    let Some(question) = question else {
        eprintln!("brain open: --question \"<text>\" is required. a case with no question is a note.");
        return 2;
    };
    let s = match parse_situation(&axes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("brain open: {e}");
            return 2;
        }
    };
    let dir = cases_dir();
    let id = lifecycle::next_id(&dir);
    match lifecycle::write_open_case(&dir, &id, &s, &question) {
        Err(e) => {
            eprintln!("brain open: {e}");
            1
        }
        Ok(path) => {
            println!("  {}", path.display());
            println!("  state: open. Next: brain match / brain propose, then brain expect.");
            0
        }
    }
}

fn cmd_expect(args: &[String]) -> i32 {
    let mut id = None;
    let mut by = None;
    let mut text = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--by" => by = it.next().cloned(),
            _ if id.is_none() => id = Some(a.clone()),
            _ => text = Some(a.clone()),
        }
    }
    let (Some(id), Some(by), Some(text)) = (id, by, text) else {
        eprintln!("brain expect: brain expect <case-id> --by YYYY-MM-DD \"<expectation>\"");
        return 2;
    };
    if !lifecycle::valid_date(&by) {
        eprintln!("brain expect: --by {by:?} is not YYYY-MM-DD");
        return 2;
    }
    if !text.is_ascii() {
        eprintln!("brain expect: the expectation must be ASCII");
        return 2;
    }
    let dir = cases_dir();
    let path = match lifecycle::find_case(&dir, &id) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("brain expect: {e}");
            return 1;
        }
    };
    let pairs = [
        ("state", "expected".to_string()),
        ("expectation", format!(">-\n  {text}")),
        ("expect_by", by.clone()),
    ];
    if let Err(e) = lifecycle::set_front_matter_fields(&path, &pairs) {
        eprintln!("brain expect: {e}");
        return 1;
    }
    println!("  {}", path.display());
    println!("  expectation: {text}");
    println!("  by: {by}");
    println!();
    println!("  COMMIT THIS FILE NOW. close will refuse an expectation that is");
    println!("  not in a prior commit. git history is the only proof this was");
    println!("  written before the outcome, and a statement that could not turn");
    println!("  out false is not an expectation.");
    0
}

fn cmd_index(args: &[String]) -> i32 {
    let root = brain_root();
    if args.first().map(String::as_str) == Some("--verify") {
        return match index::verify::verify(&root) {
            Err(e) => {
                eprintln!("brain index --verify: {e}");
                1
            }
            Ok(rep) => {
                println!("{}", index::verify::render(&rep));
                if rep.ok() {
                    0
                } else {
                    1
                }
            }
        };
    }
    match index::build::build(&root) {
        Err(e) => {
            eprintln!("brain index: {e}");
            1
        }
        Ok(rep) => {
            println!(
                "  {} documents indexed, {} spans ({} raw/derived files not indexable: \
                 binary, or derived text that must never outrank its raw original)",
                rep.documents, rep.spans, rep.skipped
            );
            if rep.hash_differs_from_manifest > 0 {
                println!(
                    "  NOTE: {} of {} indexed files hash differently from MANIFEST.tsv. \
                     run brain index --verify for the diagnosis.",
                    rep.hash_differs_from_manifest, rep.documents
                );
            }
            0
        }
    }
}

fn cmd_sources(args: &[String]) -> i32 {
    if args.len() < 2 || args[0] != "trace" {
        eprintln!("brain sources trace <claim-id>");
        return 2;
    }
    match index::trace::trace(&brain_root(), &args[1], 10) {
        Err(e) => {
            eprintln!("brain sources trace: {e}");
            1
        }
        Ok(r) => {
            println!("{}", index::trace::render(&r));
            0
        }
    }
}

fn cmd_holdout() -> i32 {
    let (base, g) = match load_base_and_graph() {
        Ok(x) => x,
        Err(e) => {
            eprintln!("brain holdout: {e}");
            return 1;
        }
    };
    let r = holdout::failures_baseline(&base, &g);
    println!("\n{}", r.render());
    0
}

fn cmd_close(args: &[String]) -> i32 {
    let mut id = None;
    let mut outcome = None;
    let mut verdict = None;
    let mut action = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--outcome" => outcome = it.next().cloned(),
            "--verdict" => verdict = it.next().cloned(),
            "--action" => action = it.next().cloned(),
            _ if id.is_none() => id = Some(a.clone()),
            other => {
                eprintln!("brain close: unexpected argument {other:?}");
                return 2;
            }
        }
    }
    let (Some(id), Some(outcome), Some(verdict), Some(action)) =
        (id, outcome, verdict, action)
    else {
        eprintln!(
            "brain close: brain close <case-id> --outcome \"<what happened>\" \
             --verdict hit|miss|partial --action <type>\n\
             --action is the KIND of move that was taken, stated by you - the \
             machine will not guess it. one of:\n  {}",
            model::situation::ActionType::all().join(", ")
        );
        return 2;
    };
    let action_type = match serde_yaml::from_str::<model::situation::ActionType>(&action) {
        Ok(t) => t,
        Err(_) => {
            eprintln!(
                "brain close: unknown action type {action:?}. one of:\n  {}",
                model::situation::ActionType::all().join(", ")
            );
            return 2;
        }
    };
    // the repository root, because the git gate asks git about a path
    let repo_root = brain_root().join("..");
    match lifecycle::close_case(&repo_root, &cases_dir(), &id, &outcome, &verdict, action_type) {
        Err(e) => {
            eprintln!("brain close: {e}");
            1
        }
        Ok(path) => {
            println!("  {}", path.display());
            println!("  verdict: {verdict}");
            println!("  outcome: {outcome}");
            println!();
            println!("  this case now joins the pile the matcher searches.");
            println!("  scoring here is PER CASE: did this precedent hold, and what");
            println!("  was different. there is no aggregate statistic, because at");
            println!("  twelve to twenty-four decisions a year there is no sample to");
            println!("  compute one over.");
            0
        }
    }
}

fn claims_of<'a>(base: &'a matching::CaseBase, case_id: &str) -> &'a [String] {
    base.0
        .iter()
        .find(|c| c.id == case_id)
        .map(|c| c.supports_claims.as_slice())
        .unwrap_or(&[])
}

/// Spec step 2's done condition: the distribution prints and 0 are invalid.
/// Invalid cannot reach here - an unknown value fails at load and names the
/// file - so the count printed is the count that loaded, with its denominator.
fn print_axis_distribution(cases: &[model::case::CaseFront]) {
    use model::situation::{AlreadyTried, CashPosition, Channel, Headcount};
    let n = cases.len();
    println!("  axes: {n} cases loaded, 0 invalid (an invalid value cannot load)");

    let mut rows: Vec<(&str, Vec<(&'static str, usize)>)> = Vec::new();
    rows.push((
        "cash_position",
        CashPosition::ALL
            .iter()
            .map(|v| (v.wire(), cases.iter().filter(|c| c.cash_position == *v).count()))
            .collect(),
    ));
    rows.push((
        "channel",
        Channel::ALL
            .iter()
            .map(|v| (v.wire(), cases.iter().filter(|c| c.channel == *v).count()))
            .collect(),
    ));
    rows.push((
        "headcount",
        Headcount::ALL
            .iter()
            .map(|v| (v.wire(), cases.iter().filter(|c| c.headcount == *v).count()))
            .collect(),
    ));
    let mut tried: Vec<(&'static str, usize)> = AlreadyTried::ALL
        .iter()
        .map(|v| {
            (
                v.wire(),
                cases.iter().filter(|c| c.already_tried.contains(v)).count(),
            )
        })
        .collect();
    tried.push((
        "[] (silent)",
        cases.iter().filter(|c| c.already_tried.is_empty()).count(),
    ));
    rows.push(("already_tried", tried));

    for (axis, counts) in rows {
        let stated: usize = counts
            .iter()
            .filter(|(k, _)| *k != "not_stated" && *k != "[] (silent)")
            .map(|(_, c)| c)
            .sum();
        println!("    {axis}: {stated} of {n} cases state it");
        for (k, c) in counts {
            println!("      {k:<22} {c:>3} of {n}");
        }
    }
}

/// The oracle: STATUS.json's counts_live, which audit_brain.py rewrites on
/// every run. Stale counts are a finding, not a licence to skip the check -
/// run python audit_brain.py first and compare again.
fn counts_live(root: &std::path::Path) -> Result<(u64, u64), String> {
    let p = root.join("STATUS.json");
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let status: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
    let live = &status["counts_live"];
    let claims = live["claims"]
        .as_u64()
        .ok_or("STATUS.json counts_live.claims is not a number")?;
    let practices = live["practices"]
        .as_u64()
        .ok_or("STATUS.json counts_live.practices is not a number")?;
    Ok((claims, practices))
}

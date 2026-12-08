//! Review stage: Compare Against SDD.
//!
//! Checks the implementation against the design contract in `sdd.json`:
//! components exist, SDD steps are implemented, environment variables and
//! connection references are present, exception matrix entries have handlers.

use super::process_coverage::{best_match, implementation_units};
use super::{ctl, ReviewContext};
use crate::models::*;
use crate::util::{normalize_key, tokens};

fn contains_key(haystack: &[String], needle: &str) -> bool {
    let n = normalize_key(needle);
    haystack.iter().any(|h| normalize_key(h) == n)
}

pub fn review(ctx: &ReviewContext, _notes: &mut Vec<String>) -> CategoryResult {
    let Some(sdd) = ctx.sdd else {
        return CategoryResult::not_applicable(Category::SddCoverage, "No SDD supplied");
    };
    let sol = ctx.solution;
    let mut controls = Vec::new();

    // Components.
    let cloud_names: Vec<String> = sol.cloud_flows.iter().map(|f| f.name.clone()).collect();
    let pad_names: Vec<String> = sol.pad_flows.iter().map(|f| f.name.clone()).collect();
    for c in &sdd.components {
        let found = match c.kind {
            ComponentKind::CloudFlow => contains_key(&cloud_names, &c.name),
            ComponentKind::PadFlow => contains_key(&pad_names, &c.name),
        };
        let kind = match c.kind {
            ComponentKind::CloudFlow => "cloud flow",
            ComponentKind::PadFlow => "desktop flow",
        };
        controls.push(
            ctl(
                "SDD Component",
                &c.name,
                &format!("{kind} '{}' exists", c.name),
                found,
                Severity::Critical,
                &format!("Create the {kind} '{}' named exactly as in the SDD", c.name),
            )
            .title(format!("SDD {kind} missing: {}", c.name)),
        );
    }

    // Steps.
    let units = implementation_units(ctx);
    for st in &sdd.steps {
        let (ratio, label) = best_match(&st.text, &units);
        let ok = ratio >= ctx.cfg.step_match_ratio;
        controls.push(
            ctl(
                "SDD Step",
                &format!("SDD step {}", st.id),
                &st.text,
                ok,
                Severity::High,
                &format!("Implement SDD step {} \"{}\" in {}", st.id, st.text, st.component),
            )
            .title(format!("SDD step {} not implemented: {}", st.id, st.text))
            .detail(format!(
                "Best match {:.0}%{}",
                ratio * 100.0,
                label.map(|l| format!(" in {l}")).unwrap_or_default()
            )),
        );
    }

    // Environment variables.
    let env_names: Vec<String> = sol.env_vars.iter().map(|e| e.schema_name.clone()).collect();
    for e in &sdd.environment_variables {
        let ok = contains_key(&env_names, &e.schema_name);
        controls.push(
            ctl(
                "SDD Environment Variable",
                &e.schema_name,
                &format!("environment variable '{}' defined", e.schema_name),
                ok,
                Severity::Medium,
                &format!("Add environment variable '{}' ({})", e.schema_name, e.var_type),
            )
            .title(format!("Environment variable missing: {}", e.schema_name)),
        );
    }

    // Connection references.
    let conn_names: Vec<String> = sol.conn_refs.iter().map(|c| c.logical_name.clone()).collect();
    let conn_connectors: Vec<String> = sol.conn_refs.iter().map(|c| c.connector.clone()).collect();
    for c in &sdd.connection_references {
        let ok = contains_key(&conn_names, &c.logical_name) || contains_key(&conn_connectors, &c.connector);
        controls.push(
            ctl(
                "SDD Connection Reference",
                &c.logical_name,
                &format!("connection reference for {} exists", c.connector),
                ok,
                Severity::Medium,
                &format!("Add connection reference '{}' for connector {}", c.logical_name, c.connector),
            )
            .title(format!("Connection reference missing: {}", c.logical_name)),
        );
    }

    // Exception matrix: every entry has a handler somewhere in the solution.
    let mut handler_tokens = std::collections::HashSet::new();
    for (_, a) in sol.all_cloud_actions() {
        if a.path.iter().any(|p| p.to_ascii_lowercase().contains("catch")) || a.name.to_ascii_lowercase().contains("exception") {
            handler_tokens.extend(tokens(&format!("{} {} {}", a.name, a.description, a.inputs_text)));
        }
        if a.is_container() {
            handler_tokens.extend(tokens(&format!("{} {}", a.name, a.expression_text)));
        }
    }
    for p in &sol.pad_flows {
        for s in &p.subflows {
            if s.has_block_error || s.has_action_error {
                handler_tokens.extend(tokens(&format!("{} {}", p.name, s.name)));
            }
        }
    }
    for e in &sdd.exception_matrix {
        // Generic catch-alls are covered by the exception framework review.
        let generic = e.description.eq_ignore_ascii_case("Unexpected system error")
            || e.description.eq_ignore_ascii_case("Business rule violation")
            || e.description.eq_ignore_ascii_case("Application unavailable or timeout");
        if generic {
            continue;
        }
        let want = tokens(&e.description);
        let hit = want.iter().filter(|t| handler_tokens.contains(*t) || units_contain(&units, t)).count();
        let ok = !want.is_empty() && hit as f64 / want.len() as f64 >= ctx.cfg.step_match_ratio;
        controls.push(
            ctl(
                "SDD Exception",
                &e.code,
                &format!("{} exception '{}' handled", e.code, e.description),
                ok,
                Severity::High,
                &format!("Add handling for {} '{}' as defined in the exception matrix", e.code, e.description),
            )
            .title(format!("Exception not handled ({}): {}", e.code, e.description))
            .tag(match e.category {
                ExceptionCategory::Business => ControlTag::BusinessException,
                ExceptionCategory::Application => ControlTag::ApplicationException,
            }),
        );
    }

    CategoryResult::from_controls(Category::SddCoverage, controls, "SDD has no verifiable elements")
}

fn units_contain(units: &[super::process_coverage::Unit], token: &str) -> bool {
    units.iter().any(|u| u.tokens.contains(token))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::design::sdd::generate_sdd;
    use crate::inputs::parse_pdd;
    use crate::solution::Solution;

    #[test]
    fn missing_components_fail() {
        let pdd = parse_pdd(
            "Process Name: Inv\nSystems: SAP\nProcess Steps:\n1. Log in to SAP and click Post\n",
            "x",
        );
        let cfg = Config::default();
        let sdd = generate_sdd(&pdd, &cfg);
        let sol = Solution::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: Some(&sdd), cfg: &cfg };
        let r = review(&ctx, &mut Vec::new());
        assert!(r.applicable);
        assert_eq!(r.implemented(), 0);
        assert!(r.controls.iter().any(|c| c.area == "SDD Component" && !c.passed));
    }
}

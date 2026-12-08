//! Review stage: Review Naming Standards.
//!
//! Naming compliance is reported and used in the deployment readiness
//! assessment but carries no weight in the completion score (the scoring
//! framework has no naming category).

use super::*;
use regex::Regex;

pub fn review(ctx: &ReviewContext) -> (CategoryResult, Option<f64>) {
    let n = &ctx.cfg.naming;
    let env_re = Regex::new(&n.env_var_pattern).expect("validated in Config");
    let sub_re = Regex::new(&n.pad_subflow_pattern).expect("validated in Config");
    let default_re = Regex::new(&n.default_action_pattern).expect("validated in Config");
    let placeholder_re = Regex::new(&n.placeholder_flow_pattern).expect("validated in Config");
    let sol = ctx.solution;
    let mut controls = Vec::new();

    for f in &sol.cloud_flows {
        controls.push(
            ctl("Flow Name", &f.name, "flow has a meaningful name", !placeholder_re.is_match(f.name.trim()) && f.name.trim().len() > 2, Severity::Low,
                "Rename the flow to <Process>_<Role>, e.g. InvoiceProcessing_Main")
                .title(format!("Placeholder flow name: {}", f.name)),
        );
        let actions: Vec<_> = f.actions.iter().filter(|a| !a.name.is_empty()).collect();
        if !actions.is_empty() {
            let defaults: Vec<&str> = actions.iter().filter(|a| default_re.is_match(&a.name)).map(|a| a.name.as_str()).collect();
            let ratio = 1.0 - defaults.len() as f64 / actions.len() as f64;
            controls.push(
                ctl("Action Names", &f.name, &format!("at least {:.0}% of actions have descriptive names", n.min_descriptive_action_ratio * 100.0),
                    ratio >= n.min_descriptive_action_ratio, Severity::Low,
                    "Rename actions to describe their purpose instead of keeping 'Compose 2', 'Condition'")
                    .title(format!("Default action names in {}", f.name))
                    .detail(format!("{:.0}% descriptive; defaults: {}", ratio * 100.0, defaults.iter().take(5).cloned().collect::<Vec<_>>().join(", "))),
            );
        }
        let bad_try = tcf_misnamed(f);
        if let Some(bad) = bad_try {
            controls.push(
                ctl("Scope Names", &f.name, "scopes are named Try / Catch / Finally", false, Severity::Low,
                    "Rename the scopes to Try, Catch and Finally")
                    .title(format!("Scopes not named Try/Catch/Finally in {}", f.name))
                    .detail(bad),
            );
        }
    }

    let prefix = if !sol.manifest.publisher_prefix.is_empty() {
        Some(sol.manifest.publisher_prefix.clone())
    } else {
        ctx.sdd.map(|s| s.publisher_prefix.clone()).filter(|p| !p.is_empty())
    };
    for e in &sol.env_vars {
        let mut ok = env_re.is_match(&e.schema_name);
        if let Some(p) = &prefix {
            ok = ok && e.schema_name.to_ascii_lowercase().starts_with(&format!("{}_", p.to_ascii_lowercase()));
        }
        controls.push(
            ctl("Environment Variable Name", &e.schema_name, "name follows <prefix>_<Name>", ok, Severity::Low,
                "Rename to <publisher prefix>_<Process>_<Name>")
                .title(format!("Environment variable name non-compliant: {}", e.schema_name)),
        );
    }
    for p in &sol.pad_flows {
        for s in &p.subflows {
            controls.push(
                ctl("Subflow Name", &format!("{} / {}", p.name, s.name), "subflow name is PascalCase", sub_re.is_match(&s.name), Severity::Low,
                    "Use PascalCase verb phrases for subflow names, e.g. LoginToSap")
                    .title(format!("Subflow name non-compliant: {}", s.name)),
            );
        }
    }

    let compliance = if controls.is_empty() {
        None
    } else {
        Some(controls.iter().filter(|c| c.passed).count() as f64 * 100.0 / controls.len() as f64)
    };
    (
        CategoryResult::from_controls(Category::NamingStandards, controls, "Nothing to check"),
        compliance,
    )
}

/// `Some(detail)` when the flow has Try/Catch/Finally structure but not under those names.
fn tcf_misnamed(f: &crate::solution::cloud::CloudFlow) -> Option<String> {
    let t = try_catch_finally(f);
    let name_ok = |s: Option<&crate::solution::cloud::ActionInfo>, want: &str| {
        s.map(|a| a.name.to_ascii_lowercase().contains(want)).unwrap_or(true)
    };
    let bad = !(name_ok(t.try_scope, "try") && name_ok(t.catch_scope, "catch") && name_ok(t.finally_scope, "finally"));
    bad.then(|| {
        format!(
            "found: {}",
            [t.try_scope, t.catch_scope, t.finally_scope]
                .iter()
                .flatten()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::solution::{cloud::parse_cloud_flow, Solution};

    #[test]
    fn default_names_and_placeholder_flow_fail() {
        let json = r#"{"properties":{"definition":{"triggers":{"T":{"type":"Request"}},"actions":{"Compose":{"type":"Compose","runAfter":{},"inputs":"x"},"Condition":{"type":"If","runAfter":{},"expression":{},"actions":{}}}}}}"#;
        let mut sol = Solution::default();
        sol.cloud_flows.push(parse_cloud_flow("Untitled", "f.json", json).unwrap());
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        let (r, compliance) = review(&ctx);
        assert!(r.controls.iter().any(|c| c.area == "Flow Name" && !c.passed));
        assert!(r.controls.iter().any(|c| c.area == "Action Names" && !c.passed));
        assert!(compliance.unwrap() < 100.0);
    }

    #[test]
    fn good_env_var_name_passes() {
        let mut sol = Solution::default();
        sol.manifest.publisher_prefix = "ctso".into();
        sol.env_vars.push(crate::solution::manifest::EnvVarDef {
            schema_name: "ctso_Inv_Mailbox".into(),
            display_name: "x".into(),
            var_type: crate::solution::manifest::EnvVarType::String,
            has_default: true,
            has_value: false,
        });
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        let (r, _) = review(&ctx);
        assert!(r.controls.iter().all(|c| c.passed));
    }
}

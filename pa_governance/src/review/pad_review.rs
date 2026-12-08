//! Review stage: Review PAD Flow.
//!
//! Verifies: subflows, reusable components, application actions and data
//! processing logic, plus error handling at subflow level.

use super::*;

pub fn review(ctx: &ReviewContext) -> CategoryResult {
    let needs_pad = ctx
        .sdd
        .map(|s| s.components.iter().any(|c| c.kind == ComponentKind::PadFlow))
        .unwrap_or(false);
    let pads = &ctx.solution.pad_flows;

    if pads.is_empty() {
        if needs_pad {
            return CategoryResult::from_controls(
                Category::PadDesign,
                vec![ctl(
                    "PAD Flow",
                    "solution",
                    "desktop flow exists as required by the SDD",
                    false,
                    Severity::Critical,
                    "Add the desktop (PAD) flow(s) defined in the SDD",
                )
                .title("Desktop flow missing from solution")],
                "",
            );
        }
        return CategoryResult::not_applicable(Category::PadDesign, "No desktop flows in solution or design");
    }

    let mut controls = Vec::new();
    for p in pads {
        let scope = p.name.as_str();

        if let Some(note) = &p.parse_note {
            // Not a failure, but the structure checks below cannot be fully trusted.
            controls.push(
                ctl("Subflows", scope, "script is organised in named subflows", false, Severity::Medium,
                    "Split the script into subflows (login, navigate, extract, post, close)")
                    .title(format!("{scope} is not structured into subflows"))
                    .detail(note.clone()),
            );
        } else {
            controls.push(
                ctl("Subflows", scope, "Main orchestrates reusable subflows", p.non_main_subflows() >= 1, Severity::Medium,
                    "Move logic out of Main into reusable subflows")
                    .title(format!("No reusable subflows in {scope}")),
            );
        }

        // Reusable components: the subflows are actually called.
        let called: std::collections::BTreeSet<String> = p
            .subflows
            .iter()
            .flat_map(|s| s.calls.iter().cloned())
            .collect();
        let uncalled: Vec<String> = p
            .subflows
            .iter()
            .filter(|s| !s.is_main && !called.contains(&s.name))
            .map(|s| s.name.clone())
            .collect();
        if p.non_main_subflows() > 0 {
            controls.push(
                ctl("Reusable Components", scope, "every subflow is called (no dead code)", uncalled.is_empty(), Severity::Low,
                    "Remove unused subflows or call them from Main")
                    .title(format!("Unused subflows in {scope}"))
                    .detail(if uncalled.is_empty() { String::new() } else { format!("Never called: {}", uncalled.join(", ")) }),
            );
        }

        // Application actions.
        controls.push(
            ctl("Application Actions", scope, "desktop flow performs application / UI actions", p.app_actions > 0 || p.ui_actions > 0,
                Severity::High, "Implement the application interaction steps")
                .title(format!("No application actions implemented in {scope}")),
        );

        // Template placeholders left behind.
        controls.push(
            ctl("Placeholders", scope, "no TODO placeholders remain", p.todo_markers == 0, Severity::High,
                "Replace template TODO placeholders with the real implementation")
                .title(format!("Unfinished template placeholders in {scope}"))
                .detail(if p.todo_markers == 0 { String::new() } else { format!("{} TODO marker(s)", p.todo_markers) }),
        );

        // Data processing logic.
        let has_logic = p.data_actions > 0 || p.control_blocks > 0;
        controls.push(
            ctl("Data Processing", scope, "data processing / decision logic present", has_logic, Severity::Low,
                "Add the data validation and transformation logic from the design")
                .title(format!("No data processing logic in {scope}")),
        );

        // Sensitive input variables.
        if p.mentions_credentials {
            controls.push(
                ctl("Sensitive Inputs", scope, "credentials are passed as sensitive variables", p.uses_sensitive_variables && p.literal_secrets.is_empty(),
                    Severity::High, "Mark credential inputs as sensitive and pass them from the cloud flow")
                    .title(format!("Credentials not handled as sensitive in {scope}")),
            );
        }
    }

    // Desktop flow is actually run from a cloud flow.
    let run_from_cloud = ctx
        .solution
        .cloud_flows
        .iter()
        .any(|f| f.actions.iter().any(is_run_desktop_action));
    if !ctx.solution.cloud_flows.is_empty() {
        controls.push(
            ctl("Integration", "solution", "a cloud flow runs the desktop flow", run_from_cloud, Severity::High,
                "Add a 'Run a flow built with Power Automate for desktop' action to the orchestrator flow")
                .title("Desktop flow is never run from a cloud flow"),
        );
    }

    CategoryResult::from_controls(Category::PadDesign, controls, "No PAD checks applicable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::solution::{pad::parse_pad_script, Solution};

    #[test]
    fn requires_pad_when_sdd_says_so() {
        let pdd = crate::inputs::parse_pdd("Process Name: X\nProcess Steps:\n1. Log in to SAP and click Post\n", "x");
        let cfg = Config::default();
        let sdd = crate::design::sdd::generate_sdd(&pdd, &cfg);
        let sol = Solution::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: Some(&sdd), cfg: &cfg };
        let r = review(&ctx);
        assert!(r.applicable && r.implemented() == 0);
    }

    #[test]
    fn structured_pad_passes() {
        let mut sol = Solution::default();
        sol.pad_flows.push(parse_pad_script(
            "P", "p",
            "FUNCTION Main GLOBAL\n    RUN Login\nEND FUNCTION\nFUNCTION Login GLOBAL\n    UIAutomation.Click Element: 'a'\nEND FUNCTION\n",
        ));
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        let r = review(&ctx);
        assert!(r.controls.iter().any(|c| c.area == "Subflows" && c.passed));
        assert!(r.controls.iter().any(|c| c.area == "Reusable Components" && c.passed));
    }

    #[test]
    fn not_applicable_without_pad() {
        let sol = Solution::default();
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        assert!(!review(&ctx).applicable);
    }
}

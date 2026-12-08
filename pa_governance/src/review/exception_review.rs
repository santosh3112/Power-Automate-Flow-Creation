//! Review stage: Review Exception Handling.
//!
//! Required controls, per cloud flow: Try scope, Catch scope (with correct
//! runAfter), Finally scope, Catch logs + notifies + terminates as Failed,
//! retry on application calls, business exception handling (terminate/branch
//! path that is not a hard failure). For PAD: block-level error handling in
//! every subflow.
//!
//! Controls are tagged Business / Application so the report can analyse each
//! exception type separately.

use super::*;
use crate::util::tokens;

pub fn review(ctx: &ReviewContext) -> CategoryResult {
    let flows = cloud_flows(ctx);
    let pads = &ctx.solution.pad_flows;
    if flows.is_empty() && pads.is_empty() {
        return CategoryResult::not_applicable(Category::ExceptionFramework, "No flows in the solution");
    }

    let wants_business = ctx
        .sdd
        .map(|s| s.exception_matrix.iter().any(|e| e.category == ExceptionCategory::Business))
        .unwrap_or(false)
        || ctx.pdd.map(|p| !p.business_exceptions.is_empty() || !p.business_rules.is_empty()).unwrap_or(false);

    let mut controls = Vec::new();

    for f in &flows {
        let scope = f.name.as_str();
        let tcf = try_catch_finally(f);

        controls.push(
            ctl("Try Scope", scope, "business logic is wrapped in a Try scope", tcf.try_scope.is_some(), Severity::High,
                "Wrap the business actions in a Scope named 'Try'")
                .title(format!("Try scope missing in {scope}"))
                .tag(ControlTag::ApplicationException),
        );
        controls.push(
            ctl("Catch Scope", scope, "a Catch scope runs after the Try scope on Failed / TimedOut", tcf.catch_scope.is_some(), Severity::Critical,
                "Implement a Catch scope with runAfter = Failed, TimedOut on the Try scope")
                .title(format!("Catch scope missing in {scope}"))
                .tag(ControlTag::ApplicationException),
        );
        controls.push(
            ctl("Finally Scope", scope, "a Finally scope always runs for cleanup", tcf.finally_scope.is_some(), Severity::High,
                "Add a Finally scope that runs after Try/Catch for every status")
                .title(format!("Finally scope missing in {scope}"))
                .tag(ControlTag::ApplicationException),
        );

        if let Some(catch) = tcf.catch_scope {
            let inside = within(f, catch);
            controls.push(
                ctl("Application Exception Handling", scope, "Catch scope logs the exception", inside.iter().any(|a| is_log_action(a)), Severity::High,
                    "Log the exception details in the Catch scope")
                    .title(format!("Catch scope does not log in {scope}"))
                    .tag(ControlTag::ApplicationException),
            );
            controls.push(
                ctl("Application Exception Handling", scope, "Catch scope notifies support", inside.iter().any(|a| is_notification_action(a)), Severity::High,
                    "Send an email / Teams message to the support mailbox from the Catch scope")
                    .title(format!("Catch scope does not notify support in {scope}"))
                    .tag(ControlTag::ApplicationException),
            );
            let terminates_failed = inside.iter().any(|a| {
                a.terminate_status.as_deref().map(|s| s.eq_ignore_ascii_case("failed")).unwrap_or(false)
            });
            controls.push(
                ctl("Application Exception Handling", scope, "Catch scope ends with Terminate (Failed) so the run is not reported as success",
                    terminates_failed, Severity::High, "End the Catch scope with a Terminate action with status Failed")
                    .title(format!("Catch scope swallows errors in {scope}"))
                    .tag(ControlTag::ApplicationException),
            );
        }

        // Retry logic on application calls.
        let calls: Vec<_> = f
            .actions
            .iter()
            .filter(|a| a.is_http() || a.api.contains("sql") || is_run_desktop_action(a))
            .collect();
        if !calls.is_empty() {
            let with_retry = calls.iter().filter(|a| a.has_retry).count();
            controls.push(
                ctl("Retry Logic", scope, "application calls have a retry policy", with_retry == calls.len(), Severity::High,
                    "Add a retry policy (fixed, 3 attempts, 30 s) to HTTP / SQL / desktop flow actions")
                    .title(format!("Retry logic missing in {scope}"))
                    .detail(format!("{with_retry}/{} calls have a retry policy", calls.len()))
                    .tag(ControlTag::ApplicationException),
            );
        }

        // Business exception handling: a validation (condition) that leads to a notification,
        // log or Terminate/Cancelled path rather than falling through.
        if wants_business {
            let conditions: Vec<_> = f.actions.iter().filter(|a| a.kind.eq_ignore_ascii_case("if") || a.kind.eq_ignore_ascii_case("switch")).collect();
            let handled = conditions.iter().any(|c| {
                f.actions.iter().any(|a| {
                    a.path.iter().any(|p| p == &c.name)
                        && (a.terminate_status.as_deref().map(|s| !s.eq_ignore_ascii_case("succeeded")).unwrap_or(false)
                            || is_log_action(a)
                            || is_notification_action(a)
                            || a.name.to_ascii_lowercase().contains("business"))
                })
            });
            controls.push(
                ctl("Business Exception Handling", scope, "business rule violations are handled without failing the run", handled, Severity::High,
                    "Add a validation Condition whose violation branch logs, notifies the business owner and skips the transaction")
                    .title(format!("Business exception handling missing in {scope}"))
                    .tag(ControlTag::BusinessException),
            );
        }
    }

    // Business exceptions in the PDD / SDD each need a visible handler.
    let mut declared: Vec<(String, ControlTag)> = Vec::new();
    if let Some(p) = ctx.pdd {
        declared.extend(p.business_exceptions.iter().map(|e| (e.clone(), ControlTag::BusinessException)));
        declared.extend(p.application_exceptions.iter().map(|e| (e.clone(), ControlTag::ApplicationException)));
    } else if let Some(s) = ctx.sdd {
        declared.extend(s.exception_matrix.iter().map(|e| {
            (
                e.description.clone(),
                match e.category {
                    ExceptionCategory::Business => ControlTag::BusinessException,
                    ExceptionCategory::Application => ControlTag::ApplicationException,
                },
            )
        }));
    }
    if !declared.is_empty() {
        let mut handler_tokens = std::collections::HashSet::new();
        for f in &flows {
            for a in &f.actions {
                if a.is_container() || a.terminate_status.is_some() || is_log_action(a) || is_notification_action(a) || a.path.iter().any(|p| p.to_ascii_lowercase().contains("catch")) {
                    handler_tokens.extend(tokens(&format!("{} {} {} {}", a.name, a.description, a.expression_text, a.inputs_text)));
                }
            }
        }
        for p in pads {
            for s in &p.subflows {
                handler_tokens.extend(tokens(&format!("{} {}", p.name, s.name)));
            }
        }
        for (text, tag) in declared {
            let want = tokens(&text);
            let hit = want.iter().filter(|t| handler_tokens.contains(*t)).count();
            let ok = !want.is_empty() && hit as f64 / want.len() as f64 >= ctx.cfg.step_match_ratio;
            let kind = if tag == ControlTag::BusinessException { "Business" } else { "Application" };
            controls.push(
                ctl(&format!("{kind} Exception Handling"), &text, &format!("'{text}' has a handler"), ok, Severity::High,
                    &format!("Implement handling for the {} exception '{}'", kind.to_ascii_lowercase(), text))
                    .title(format!("{kind} exception not handled: {text}"))
                    .tag(tag),
            );
        }
    }

    // PAD: block-level error handling.
    for p in pads {
        for s in &p.subflows {
            let touches_app = s.actions.iter().any(|a| !a.starts_with("Variables.") && !a.starts_with("Text."));
            if !touches_app && !s.is_main {
                continue;
            }
            controls.push(
                ctl("Application Exception Handling", &format!("{} / {}", p.name, s.name), "subflow has an ON BLOCK ERROR handler",
                    s.has_block_error || s.has_action_error, Severity::High,
                    "Add 'On block error' handling to the subflow and rethrow so the cloud flow Catch scope runs")
                    .title(format!("Error handling missing in desktop subflow {} / {}", p.name, s.name))
                    .tag(ControlTag::ApplicationException),
            );
        }
        let any_retry = p.subflows.iter().any(|s| s.has_retry);
        if p.ui_actions > 0 {
            controls.push(
                ctl("Retry Logic", &p.name, "UI interactions have retry on error", any_retry, Severity::Medium,
                    "Configure retry (number of attempts, interval) on UI actions or wrap them in a retry loop")
                    .title(format!("Retry logic missing in desktop flow {}", p.name))
                    .tag(ControlTag::ApplicationException),
            );
        }
    }

    CategoryResult::from_controls(Category::ExceptionFramework, controls, "No exception controls applicable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::solution::{cloud::parse_cloud_flow, Solution};

    #[test]
    fn full_try_catch_finally_passes() {
        let mut sol = Solution::default();
        let flow = parse_cloud_flow("F", "f.json", crate::solution::cloud::tests_sample()).unwrap();
        sol.cloud_flows.push(flow);
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        let r = review(&ctx);
        for area in ["Try Scope", "Catch Scope", "Finally Scope"] {
            assert!(r.controls.iter().any(|c| c.area == area && c.passed), "{area} should pass");
        }
        // Catch scope in the sample is empty, so logging / notification fail.
        assert!(r.controls.iter().any(|c| c.requirement.contains("logs") && !c.passed));
    }

    #[test]
    fn flat_flow_fails_all_scopes() {
        let json = r#"{"properties":{"definition":{"triggers":{"T":{"type":"Request"}},"actions":{"A":{"type":"Compose","runAfter":{},"inputs":"x"}}}}}"#;
        let mut sol = Solution::default();
        sol.cloud_flows.push(parse_cloud_flow("F", "f.json", json).unwrap());
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        let r = review(&ctx);
        assert_eq!(r.implemented(), 0);
        assert_eq!(r.required(), 3);
    }
}

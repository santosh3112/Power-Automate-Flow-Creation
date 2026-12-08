//! Review stage: Review Cloud Flow.
//!
//! Verifies, per cloud flow: trigger, actions, approvals, notifications,
//! API integrations (retry policy), environment variables, and flow state.

use super::*;

/// Checks that apply to every cloud flow.
pub fn review(ctx: &ReviewContext) -> CategoryResult {
    let flows = cloud_flows(ctx);
    if flows.is_empty() {
        return CategoryResult::not_applicable(Category::CloudFlowDesign, "No cloud flows in the solution");
    }
    let sdd = ctx.sdd;
    let pdd = ctx.pdd;
    let wants_approval = sdd
        .map(|s| s.steps.iter().any(|x| x.kind == StepKind::Approval))
        .unwrap_or(false)
        || pdd.map(|p| p.steps.iter().any(|t| crate::design::sdd::classify_step(t) == StepKind::Approval)).unwrap_or(false);
    let wants_notification = sdd
        .map(|s| s.steps.iter().any(|x| x.kind == StepKind::Notification))
        .unwrap_or(false)
        || pdd.map(|p| p.steps.iter().any(|t| crate::design::sdd::classify_step(t) == StepKind::Notification)).unwrap_or(false);

    let mut controls = Vec::new();

    for f in &flows {
        let scope = f.name.as_str();

        // Trigger.
        controls.push(
            ctl("Trigger", scope, "flow has a trigger", f.trigger.is_some(), Severity::Critical, "Add a trigger to the flow")
                .title(format!("Trigger missing in {scope}")),
        );

        // Actions.
        let real_actions = f.actions.iter().filter(|a| !a.is_container()).count();
        controls.push(
            ctl("Actions", scope, "flow contains functional actions", real_actions > 0, Severity::Critical, "Implement the business actions inside the Try scope")
                .title(format!("No functional actions in {scope}")),
        );

        // Template stubs left behind.
        let stubs: Vec<&str> = f.actions.iter().filter(|a| a.is_stub).map(|a| a.name.as_str()).collect();
        controls.push(
            ctl("Placeholders", scope, "no TODO placeholders remain", stubs.is_empty(), Severity::High,
                "Replace template TODO placeholders with real configuration")
                .title(format!("Unfinished template placeholders in {scope}"))
                .detail(if stubs.is_empty() { String::new() } else { format!("Actions: {}", stubs.join(", ")) }),
        );

        // Flow is turned on.
        if let Some(on) = f.activated {
            controls.push(
                ctl("Flow State", scope, "flow is turned on", on, Severity::Medium, "Turn the flow on after import")
                    .title(format!("Flow is turned off: {scope}")),
            );
        }

        // API integrations: retry policy on external calls.
        let external: Vec<_> = f.actions.iter().filter(|a| a.is_external_call()).collect();
        for a in &external {
            // A connector action is only a "network risk" if it talks to an external system.
            // Dataverse logging and approvals/notifications are reliable platform calls.
            if a.is_http() || a.api.contains("sql") || a.api.contains("sap") {
                controls.push(
                    ctl("API Integration", &format!("{scope} / {}", a.name), "external call has an explicit retry policy",
                        a.has_retry, Severity::Medium, "Add a retry policy (fixed, 3 attempts) to the action")
                        .title(format!("Retry policy missing on {}", a.name))
                        .detail(if a.retry_disabled { "Retry is explicitly disabled".to_string() } else { String::new() }),
                );
            }
        }

        // Environment variables: the flow reads configuration from parameters, not literals.
        let literals: Vec<String> = f
            .actions
            .iter()
            .flat_map(|a| a.hardcoded_urls.iter().chain(a.hardcoded_emails.iter()).cloned())
            .collect();
        controls.push(
            ctl("Environment Variables", scope, "URLs and mailbox addresses come from environment variables", literals.is_empty(), Severity::Medium,
                "Move literal URLs / addresses into environment variables")
                .title(format!("Hard-coded URLs or addresses in {scope}"))
                .detail(if literals.is_empty() { String::new() } else { format!("e.g. {}", literals.iter().take(3).cloned().collect::<Vec<_>>().join(", ")) }),
        );

        // Environment variables referenced but not defined in the solution.
        if !f.env_vars_used.is_empty() {
            let undefined: Vec<&String> = f
                .env_vars_used
                .iter()
                .filter(|v| !ctx.solution.env_vars.iter().any(|d| &d.schema_name == *v))
                .collect();
            controls.push(
                ctl("Environment Variables", scope, "every referenced environment variable is defined in the solution",
                    undefined.is_empty(), Severity::High, "Add the missing environment variable definitions to the solution")
                    .title(format!("Undefined environment variables used in {scope}"))
                    .detail(if undefined.is_empty() { String::new() } else { format!("Missing: {}", undefined.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")) }),
            );
        }
    }

    // Approvals: designed -> implemented, and outcome handled.
    let approvals: Vec<_> = flows.iter().flat_map(|f| f.actions.iter().map(move |a| (*f, a))).filter(|(_, a)| is_approval_action(a)).collect();
    if wants_approval {
        controls.push(
            ctl("Approvals", "solution", "an approval action is implemented", !approvals.is_empty(), Severity::High,
                "Add an Approvals action (Start and wait for an approval)")
                .title("Approval step not implemented".to_string()),
        );
    }
    for (f, a) in &approvals {
        let handles_outcome = f.actions.iter().any(|x| {
            x.is_container()
                && x.path.iter().chain(std::iter::once(&x.name)).any(|_| true)
                && (x.expression_text.to_ascii_lowercase().contains("outcome")
                    || x.expression_text.to_ascii_lowercase().contains("approve")
                    || x.expression_text.to_ascii_lowercase().contains("reject"))
        });
        controls.push(
            ctl("Approvals", &format!("{} / {}", f.name, a.name), "approval outcome (approve / reject) is evaluated", handles_outcome,
                Severity::High, "Add a Condition on the approval Outcome and handle the Reject path")
                .title(format!("Approval outcome not handled after {}", a.name)),
        );
    }

    // Notifications.
    let has_notification = flows.iter().any(|f| f.actions.iter().any(is_notification_action));
    if wants_notification {
        controls.push(
            ctl("Notifications", "solution", "a notification action is implemented", has_notification, Severity::Medium,
                "Add the email / Teams notification action defined in the design")
                .title("Notification step not implemented".to_string()),
        );
    }

    CategoryResult::from_controls(Category::CloudFlowDesign, controls, "No cloud flow checks applicable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::solution::{cloud::parse_cloud_flow, Solution};

    #[test]
    fn flags_missing_retry_and_hardcoded_url() {
        let json = r#"{"properties":{"definition":{"triggers":{"T":{"type":"Request"}},"actions":{"Call":{"type":"Http","runAfter":{},"inputs":{"method":"GET","uri":"https://api.example.com/x"}}}}}}"#;
        let mut sol = Solution::default();
        sol.cloud_flows.push(parse_cloud_flow("F", "f.json", json).unwrap());
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        let r = review(&ctx);
        assert!(r.controls.iter().any(|c| c.area == "API Integration" && !c.passed));
        assert!(r.controls.iter().any(|c| c.area == "Environment Variables" && !c.passed));
        assert!(r.controls.iter().any(|c| c.area == "Trigger" && c.passed));
    }
}

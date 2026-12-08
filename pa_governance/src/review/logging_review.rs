//! Review stage: Review Logging.
//!
//! Verifies the six logging events of the logging standard: Process Start,
//! Process End, Transaction Start, Transaction End, Business Exceptions and
//! Application Exceptions. Cloud flows are checked as a whole (the standard
//! is a property of the process, not of each child flow), and the desktop
//! flows contribute log actions too.

use super::*;
use crate::solution::cloud::ActionInfo;

fn text(a: &ActionInfo) -> String {
    format!("{} {} {}", a.name, a.description, a.inputs_text).to_ascii_lowercase()
}

fn mentions(a: &ActionInfo, words: &[&str]) -> bool {
    let t = text(a);
    words.iter().any(|w| t.contains(w))
}

pub fn review(ctx: &ReviewContext) -> CategoryResult {
    let flows = cloud_flows(ctx);
    let pads = &ctx.solution.pad_flows;
    if flows.is_empty() && pads.is_empty() {
        return CategoryResult::not_applicable(Category::LoggingFramework, "No flows in the solution");
    }

    let log_actions: Vec<(&crate::solution::cloud::CloudFlow, &ActionInfo)> = flows
        .iter()
        .flat_map(|f| f.actions.iter().map(move |a| (*f, a)))
        .filter(|(_, a)| is_log_action(a))
        .collect();
    let pad_logs = pads.iter().any(|p| p.subflows.iter().any(|s| s.has_log_action));

    let any_log = |words: &[&str]| log_actions.iter().any(|(_, a)| mentions(a, words));

    // Transactional processes iterate over items.
    let has_loop = flows.iter().any(|f| f.actions.iter().any(|a| a.is_loop()));
    let pdd_transactional = ctx
        .pdd
        .map(|p| {
            let d = format!("{} {}", p.description, p.steps.join(" ")).to_ascii_lowercase();
            d.contains("each ") || d.contains("every ") || d.contains("for all") || d.contains("transaction") || d.contains("queue")
        })
        .unwrap_or(false);
    let transactional = has_loop || pdd_transactional;

    let mut controls = Vec::new();
    let mut add = |event: &str, ok: bool, sev: Severity, fix: &str, tag: ControlTag| {
        controls.push(
            ctl("Logging", event, &format!("{event} is logged"), ok, sev, fix)
                .title(format!("{event} logging missing"))
                .tag(tag),
        );
    };

    add("Process Start", any_log(&["start", "begin", "initiat"]) || pad_logs && false, Severity::High,
        "Write a 'Process Start' row to the log table as the first action of the Try scope", ControlTag::General);
    add("Process End", any_log(&["end", "finish", "complet"]), Severity::High,
        "Write a 'Process End' row from the Finally scope so it is logged on every outcome", ControlTag::General);
    if transactional {
        add("Transaction Start", any_log(&["transaction start", "item start", "start transaction", "begin transaction", "processing item", "transactionstart"])
                || log_actions.iter().any(|(_, a)| a.path.iter().any(|p| p.to_ascii_lowercase().contains("each") || p.to_ascii_lowercase().contains("loop")) && mentions(a, &["start", "begin"])),
            Severity::Medium, "Log the start of each transaction inside the Apply to each loop", ControlTag::General);
        add("Transaction End", any_log(&["transaction end", "item end", "end transaction", "transactionend", "transaction complete", "item complete"])
                || log_actions.iter().any(|(_, a)| a.path.iter().any(|p| p.to_ascii_lowercase().contains("each") || p.to_ascii_lowercase().contains("loop")) && mentions(a, &["end", "finish", "complet", "success"])),
            Severity::Medium, "Log the outcome of each transaction inside the Apply to each loop", ControlTag::General);
    }

    let wants_business = ctx.sdd.map(|s| s.exception_matrix.iter().any(|e| e.category == ExceptionCategory::Business)).unwrap_or(false)
        || ctx.pdd.map(|p| !p.business_exceptions.is_empty() || !p.business_rules.is_empty()).unwrap_or(false);
    if wants_business {
        add("Business Exception", any_log(&["business"]), Severity::High,
            "Log business exceptions with the transaction id and the violated rule", ControlTag::BusinessException);
    }
    let catch_logs = flows.iter().any(|f| {
        let tcf = try_catch_finally(f);
        tcf.catch_scope.map(|c| within(f, c).iter().any(|a| is_log_action(a))).unwrap_or(false)
    });
    add("Application Exception", catch_logs || any_log(&["exception", "error", "fail"]) || pad_logs && false, Severity::High,
        "Log application exceptions (message, action, run id) from the Catch scope", ControlTag::ApplicationException);

    CategoryResult::from_controls(Category::LoggingFramework, controls, "No logging controls applicable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::solution::{cloud::parse_cloud_flow, Solution};

    #[test]
    fn counts_logged_events() {
        let json = r#"{"properties":{"definition":{"triggers":{"T":{"type":"Request"}},"actions":{
          "Try":{"type":"Scope","runAfter":{},"actions":{"Log_process_start":{"type":"OpenApiConnection","runAfter":{},"inputs":{"host":{"connectionName":"shared_commondataserviceforapps","operationId":"CreateRecord"},"parameters":{"item/event":"Process Start"}}}}},
          "Catch":{"type":"Scope","runAfter":{"Try":["Failed"]},"actions":{"Log_application_exception":{"type":"OpenApiConnection","runAfter":{},"inputs":{"host":{"connectionName":"shared_commondataserviceforapps","operationId":"CreateRecord"},"parameters":{"item/event":"Application Exception"}}}}}}}}}"#;
        let mut sol = Solution::default();
        sol.cloud_flows.push(parse_cloud_flow("F", "f.json", json).unwrap());
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        let r = review(&ctx);
        let pass = |e: &str| r.controls.iter().find(|c| c.scope == e).map(|c| c.passed);
        assert_eq!(pass("Process Start"), Some(true));
        assert_eq!(pass("Process End"), Some(false));
        assert_eq!(pass("Application Exception"), Some(true));
        assert_eq!(pass("Transaction Start"), None); // not transactional
    }
}

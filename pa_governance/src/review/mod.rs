//! Review Process: runs every review stage and produces a [`ReviewResult`].
//!
//! Stages (one module each, in the order of the requirement's flow):
//!
//! 1. `process_coverage`  - PDD steps and business rules vs implementation
//! 2. `sdd_compare`       - Compare against SDD (components, env vars, connections)
//! 3. `cloud_review`      - Review Cloud Flow
//! 4. `pad_review`        - Review PAD Flow
//! 5. `exception_review`  - Review Exception Handling
//! 6. `logging_review`    - Review Logging
//! 7. `security_review`   - Security Coverage
//! 8. `naming_review`     - Review Naming Standards
//!
//! Every stage emits [`Control`]s (verifiable requirements); coverage is
//! `implemented controls / required controls`. Stages never invent controls
//! that the design does not call for, so an automation without desktop flows
//! is not penalised for PAD coverage.

pub mod cloud_review;
pub mod exception_review;
pub mod logging_review;
pub mod naming_review;
pub mod pad_review;
pub mod process_coverage;
pub mod sdd_compare;
pub mod security_review;

use crate::config::Config;
use crate::models::*;
use crate::scoring;
use crate::solution::Solution;
use crate::util::now_iso;

/// Everything a review stage can look at.
pub struct ReviewContext<'a> {
    pub solution: &'a Solution,
    pub pdd: Option<&'a Pdd>,
    pub sdd: Option<&'a Sdd>,
    pub cfg: &'a Config,
}

/// Run the full review pipeline.
pub fn run(solution: &Solution, pdd: Option<&Pdd>, sdd: Option<&Sdd>, cfg: &Config) -> ReviewResult {
    let ctx = ReviewContext { solution, pdd, sdd, cfg };
    let mut notes: Vec<String> = Vec::new();
    notes.extend(solution.warnings.iter().cloned());

    let mut categories: Vec<CategoryResult> = Vec::new();
    categories.push(process_coverage::review(&ctx, &mut notes));
    categories.push(sdd_compare::review(&ctx, &mut notes));
    categories.push(cloud_review::review(&ctx));
    categories.push(pad_review::review(&ctx));
    categories.push(exception_review::review(&ctx));
    categories.push(logging_review::review(&ctx));
    categories.push(security_review::review(&ctx));
    let (naming, naming_compliance) = naming_review::review(&ctx);
    categories.push(naming);

    let score = scoring::calculate(&categories, cfg);
    let findings = scoring::findings(&categories);
    let recommendations = scoring::recommendations(&findings);
    let deployment = scoring::deployment(&categories, &score, &findings, naming_compliance, solution, cfg);

    if solution.cloud_flows.iter().any(|f| f.parse_error.is_some()) {
        notes.push("One or more cloud flow definitions could not be parsed; they were excluded from the checks.".into());
    }
    if pdd.is_none() {
        notes.push("No PDD supplied: PDD Coverage is not assessed and its weight is redistributed over the other categories.".into());
    }
    if sdd.is_none() {
        notes.push("No SDD supplied: SDD Coverage is not assessed and its weight is redistributed over the other categories.".into());
    }
    if score.assessed_weight_pct < 100.0 {
        notes.push(format!(
            "Only {:.0}% of the configured scoring weight could be assessed.",
            score.assessed_weight_pct
        ));
    }

    ReviewResult {
        bot_name: pdd
            .map(|p| p.process_name.clone())
            .or_else(|| sdd.map(|s| s.process_name.clone()))
            .unwrap_or_else(|| solution.display_name()),
        generated_at: now_iso(),
        solution: SolutionSummary {
            name: solution.display_name(),
            unique_name: solution.manifest.unique_name.clone(),
            version: solution.manifest.version.clone(),
            managed: solution.manifest.managed,
            cloud_flows: solution.cloud_flows.len(),
            pad_flows: solution.pad_flows.len(),
            environment_variables: solution.env_vars.len(),
            connection_references: solution.conn_refs.len(),
            custom_components: solution.custom_components.len(),
            total_files: solution.total_files,
        },
        categories,
        score,
        findings,
        recommendations,
        deployment,
        naming_compliance,
        notes,
    }
}

// ---------------------------------------------------------------------------
// Helpers shared by review stages
// ---------------------------------------------------------------------------

/// Cloud flows that orchestrate a process (all of them; child flows are
/// reviewed with the same rules because they can fail on their own).
pub fn cloud_flows<'a>(ctx: &ReviewContext<'a>) -> Vec<&'a crate::solution::cloud::CloudFlow> {
    ctx.solution
        .cloud_flows
        .iter()
        .filter(|f| f.parse_error.is_none())
        .collect()
}

/// Names of top-level scopes by role.
pub struct TryCatchFinally<'a> {
    pub try_scope: Option<&'a crate::solution::cloud::ActionInfo>,
    pub catch_scope: Option<&'a crate::solution::cloud::ActionInfo>,
    pub finally_scope: Option<&'a crate::solution::cloud::ActionInfo>,
}

/// Recognise Try/Catch/Finally by `runAfter` structure, not just by name:
///
/// * Catch  = top-level Scope that runs after another scope on Failed/TimedOut
/// * Finally = top-level Scope that runs after all statuses (or after the catch)
/// * Try    = top-level Scope that is the target of both
///
/// Names `Try`, `Catch`, `Finally` are accepted as a hint when the structure is ambiguous.
pub fn try_catch_finally(flow: &crate::solution::cloud::CloudFlow) -> TryCatchFinally<'_> {
    let scopes: Vec<_> = flow.top_level().filter(|a| a.is_scope()).collect();
    let by_name = |needle: &str| {
        scopes
            .iter()
            .copied()
            .find(|a| a.name.to_ascii_lowercase().contains(needle))
    };

    let catch_scope = scopes
        .iter()
        .copied()
        .find(|a| {
            let s = a.run_after_statuses();
            (s.contains("failed") || s.contains("timedout"))
                && !(s.contains("succeeded") && s.contains("skipped"))
        })
        .or_else(|| by_name("catch"));
    let finally_scope = scopes
        .iter()
        .copied()
        .find(|a| {
            let s = a.run_after_statuses();
            s.contains("succeeded") && s.contains("failed") && s.contains("skipped")
        })
        .or_else(|| by_name("finally"));
    let try_scope = by_name("try").or_else(|| {
        scopes
            .iter()
            .copied()
            .find(|a| a.run_after.is_empty() && Some(a.name.as_str()) != catch_scope.map(|c| c.name.as_str()))
    });
    TryCatchFinally { try_scope, catch_scope, finally_scope }
}

/// All actions below (or equal to) `scope`, in flow order.
pub fn within<'a>(
    flow: &'a crate::solution::cloud::CloudFlow,
    scope: &crate::solution::cloud::ActionInfo,
) -> Vec<&'a crate::solution::cloud::ActionInfo> {
    flow.actions
        .iter()
        .filter(|a| a.path.iter().any(|p| p == &scope.name))
        .collect()
}

/// True for an action that writes to a log / audit store.
pub fn is_log_action(a: &crate::solution::cloud::ActionInfo) -> bool {
    let t = format!("{} {} {}", a.name, a.description, a.inputs_text).to_ascii_lowercase();
    let writes = matches!(
        a.operation_id.to_ascii_lowercase().as_str(),
        "createrecord" | "postitem" | "additem" | "createitem" | "appendtofile" | "createfile" | "updaterecord"
            | "createrow" | "insertrow" | "inserttablerow" | "addarow"
    ) || a.is_http()
        || a.name.to_ascii_lowercase().contains("log");
    writes && (t.contains("log") || t.contains("audit") || t.contains("processlog") || t.contains("transaction"))
}

pub fn is_notification_action(a: &crate::solution::cloud::ActionInfo) -> bool {
    let op = a.op_text();
    op.contains("sendemail")
        || op.contains("send_an_email")
        || op.contains("postmessage")
        || op.contains("postcard")
        || op.contains("sendmail")
        || op.contains("send_email")
        || op.contains("notification")
        || a.name.to_ascii_lowercase().contains("notify")
}

pub fn is_approval_action(a: &crate::solution::cloud::ActionInfo) -> bool {
    let op = a.op_text();
    op.contains("approval") || op.contains("approv")
}

pub fn is_run_desktop_action(a: &crate::solution::cloud::ActionInfo) -> bool {
    let op = a.op_text();
    op.contains("runuiflow") || op.contains("desktop") || a.api.contains("shared_uiflow")
}

/// Short helper for building controls.
pub fn ctl(
    area: &str,
    scope: &str,
    requirement: &str,
    passed: bool,
    severity: Severity,
    remediation: &str,
) -> Control {
    Control::new(area, scope, requirement, passed, severity, remediation)
}

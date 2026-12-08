//! Review stage: Process Coverage (PDD).
//!
//! "Verify whether all business steps from the PDD are implemented."
//! A PDD step is implemented when enough of its significant words (stemmed,
//! with automation synonyms) appear in the text of a single flow action or a
//! single desktop action / subflow. Each PDD business rule is checked the same way
//! against condition expressions and action names.

use super::{cloud_flows, ctl, ReviewContext};
use crate::models::*;
use crate::solution::cloud::CloudFlow;
use crate::util::tokens;
use std::collections::HashSet;

/// One searchable unit of the implementation (an action, subflow or flow).
pub struct Unit {
    pub label: String,
    pub tokens: HashSet<String>,
}

fn cloud_units(f: &CloudFlow) -> Vec<Unit> {
    let mut units = Vec::new();
    units.push(Unit {
        label: format!("{} (flow)", f.name),
        tokens: tokens(&f.name),
    });
    for a in &f.actions {
        // Template placeholders are not implemented work.
        if a.is_stub || matches!(a.name.as_str(), "Try" | "Catch" | "Finally") {
            continue;
        }
        let text = format!(
            "{} {} {} {} {}",
            a.name, a.description, a.operation_id, a.api, a.expression_text
        );
        units.push(Unit {
            label: format!("{} / {}", f.name, a.name),
            tokens: tokens(&text),
        });
    }
    if let Some(t) = &f.trigger {
        units.push(Unit {
            label: format!("{} / trigger {}", f.name, t.name),
            tokens: tokens(&format!("{} {} {}", t.name, t.operation_id, t.api)),
        });
    }
    units
}

/// Build the implementation index used to match PDD / SDD text.
pub fn implementation_units(ctx: &ReviewContext) -> Vec<Unit> {
    let mut units = Vec::new();
    for f in cloud_flows(ctx) {
        units.extend(cloud_units(f));
    }
    for p in &ctx.solution.pad_flows {
        units.push(Unit {
            label: format!("{} (desktop flow)", p.name),
            tokens: tokens(&p.name),
        });
        for s in &p.subflows {
            let mut text = format!("{} {}", p.name, s.name);
            for a in &s.actions {
                text.push(' ');
                text.push_str(a);
            }
            for c in &s.calls {
                text.push(' ');
                text.push_str(c);
            }
            units.push(Unit {
                label: format!("{} / {}", p.name, s.name),
                tokens: tokens(&text),
            });
        }
    }
    units
}

/// Best matching unit for `text`: (ratio of the text's tokens found, label).
pub fn best_match(text: &str, units: &[Unit]) -> (f64, Option<String>) {
    let want = tokens(text);
    if want.is_empty() {
        return (0.0, None);
    }
    let mut best = (0.0, None);
    for u in units {
        let hit = want.iter().filter(|t| u.tokens.contains(*t)).count();
        let ratio = hit as f64 / want.len() as f64;
        if ratio > best.0 {
            best = (ratio, Some(u.label.clone()));
        }
    }
    best
}

/// Match using the union of tokens for the whole flow, which lets a step like
/// "Validate invoice number" be satisfied by a Condition action in a flow
/// whose name carries "invoice".
fn best_match_with_flow_context(text: &str, ctx: &ReviewContext) -> (f64, Option<String>) {
    let want = tokens(text);
    if want.is_empty() {
        return (0.0, None);
    }
    let mut best = (0.0, None);
    for f in cloud_flows(ctx) {
        let flow_tokens = tokens(&f.name);
        for a in f.actions.iter().filter(|a| !a.is_stub) {
            let a_tokens = tokens(&format!(
                "{} {} {} {} {}",
                a.name, a.description, a.operation_id, a.api, a.expression_text
            ));
            let hit = want
                .iter()
                .filter(|t| a_tokens.contains(*t) || flow_tokens.contains(*t))
                .count();
            // The action itself must carry at least one of the words.
            if !want.iter().any(|t| a_tokens.contains(t)) {
                continue;
            }
            let ratio = hit as f64 / want.len() as f64;
            if ratio > best.0 {
                best = (ratio, Some(format!("{} / {}", f.name, a.name)));
            }
        }
    }
    best
}

pub fn review(ctx: &ReviewContext, notes: &mut Vec<String>) -> CategoryResult {
    let Some(pdd) = ctx.pdd else {
        return CategoryResult::not_applicable(Category::PddCoverage, "No PDD supplied");
    };
    let units = implementation_units(ctx);
    let threshold = ctx.cfg.step_match_ratio;
    let mut controls = Vec::new();

    for (i, step) in pdd.steps.iter().enumerate() {
        let (r1, l1) = best_match(step, &units);
        let (r2, l2) = best_match_with_flow_context(step, ctx);
        let (ratio, label) = if r1 >= r2 { (r1, l1) } else { (r2, l2) };
        let ok = ratio >= threshold;
        let mut c = ctl(
            "Business Step",
            &format!("PDD step {}", i + 1),
            step,
            ok,
            Severity::High,
            &format!("Implement PDD step {} \"{}\" in the cloud or desktop flow", i + 1, step),
        )
        .title(format!("PDD step {} not implemented: {}", i + 1, step));
        c = if ok {
            c.detail(format!("Matched {:.0}% to {}", ratio * 100.0, label.unwrap_or_default()))
        } else {
            c.detail(format!(
                "Best match {:.0}% (needs {:.0}%){}",
                ratio * 100.0,
                threshold * 100.0,
                label.map(|l| format!(" in {l}")).unwrap_or_default()
            ))
        };
        controls.push(c);
    }

    for (i, rule) in pdd.business_rules.iter().enumerate() {
        let (r1, l1) = best_match(rule, &units);
        let (r2, l2) = best_match_with_flow_context(rule, ctx);
        let (ratio, label) = if r1 >= r2 { (r1, l1) } else { (r2, l2) };
        let ok = ratio >= threshold;
        controls.push(
            ctl(
                "Business Rule",
                &format!("PDD business rule {}", i + 1),
                rule,
                ok,
                Severity::High,
                &format!("Add business validation for rule \"{}\"", rule),
            )
            .title(format!("Business rule not implemented: {rule}"))
            .detail(match (ok, label) {
                (true, Some(l)) => format!("Matched {:.0}% to {l}", ratio * 100.0),
                (_, Some(l)) => format!("Best match {:.0}% in {l}", ratio * 100.0),
                _ => "No related action found".into(),
            }),
        );
    }

    if units.len() <= 1 {
        notes.push("No flow actions were available to match PDD steps against.".into());
    }
    notes.push(format!(
        "PDD steps are matched to flow actions by keyword similarity (>= {:.0}% of a step's significant words). Review the 'detail' column of unmatched steps; rename actions to mirror PDD wording to improve matching.",
        threshold * 100.0
    ));
    CategoryResult::from_controls(Category::PddCoverage, controls, "PDD has no steps")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::inputs::parse_pdd;
    use crate::solution::{cloud::parse_cloud_flow, Solution};

    fn solution() -> Solution {
        let json = r#"{"properties":{"definition":{"triggers":{"When_a_new_invoice_email_arrives":{"type":"OpenApiConnection","inputs":{"host":{"connectionName":"shared_office365","operationId":"OnNewEmailV3"}}}},
          "actions":{"Validate_invoice_number":{"type":"If","runAfter":{},"expression":{"equals":["a","b"]},"actions":{}},
                     "Send_approval_request_to_manager":{"type":"OpenApiConnection","runAfter":{},"inputs":{"host":{"connectionName":"shared_approvals","operationId":"CreateAnApprovalAndWaitForResponse"}}}}}}}"#;
        let mut s = Solution::default();
        s.cloud_flows.push(parse_cloud_flow("InvoiceProcessing_Main", "f.json", json).unwrap());
        s
    }

    #[test]
    fn counts_implemented_steps() {
        let pdd = parse_pdd(
            "Process Name: Inv\nProcess Steps:\n1. Validate invoice number\n2. Send approval request to the manager\n3. Post the invoice to the general ledger\nBusiness Rules:\n- Invoices above 10000 need manager approval\n",
            "x",
        );
        let sol = solution();
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: Some(&pdd), sdd: None, cfg: &cfg };
        let r = review(&ctx, &mut Vec::new());
        let passed: Vec<bool> = r.controls.iter().map(|c| c.passed).collect();
        assert_eq!(passed[0..3], [true, true, false]);
        assert_eq!(r.controls.len(), 4);
    }

    #[test]
    fn no_pdd_is_not_applicable() {
        let sol = solution();
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        assert!(!review(&ctx, &mut Vec::new()).applicable);
    }
}

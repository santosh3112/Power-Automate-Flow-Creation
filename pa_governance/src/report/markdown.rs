//! Markdown reports: Code Review Report, Compliance Report, Business /
//! Application Exception Analysis, Improvement Recommendations.

use super::summary::cov;
use crate::models::*;
use crate::util::{md_cell, pct};

fn bar(p: f64) -> String {
    let filled = ((p / 10.0).round() as usize).min(10);
    format!("{}{}", "#".repeat(filled), ".".repeat(10 - filled))
}

fn score_table(r: &ReviewResult) -> String {
    let mut s = String::from(
        "| Category | Weight | Required | Implemented | Coverage | Contribution |\n|---|---|---|---|---|---|\n",
    );
    for c in &r.score.categories {
        if c.applicable {
            s.push_str(&format!(
                "| {} | {:.0}% | {} | {} | {} `{}` | {:.1} pts |\n",
                c.label,
                c.weight,
                c.required,
                c.implemented,
                pct(c.coverage.unwrap_or(0.0)),
                bar(c.coverage.unwrap_or(0.0)),
                c.points
            ));
        } else {
            s.push_str(&format!("| {} | {:.0}% | - | - | N/A (not assessed) | - |\n", c.label, c.weight));
        }
    }
    s
}

fn findings_table(findings: &[&Finding]) -> String {
    if findings.is_empty() {
        return "None.\n".into();
    }
    let mut s = String::from("| ID | Severity | Where | Finding | Recommended action |\n|---|---|---|---|---|\n");
    for f in findings {
        s.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            f.id,
            f.severity.label(),
            md_cell(&f.scope),
            md_cell(&f.title),
            md_cell(&f.recommendation)
        ));
    }
    s
}

pub fn full_report(r: &ReviewResult) -> String {
    let mut s = format!("# Code Review Report: {}\n\n", r.bot_name);
    s.push_str(&format!("Generated {}\n\n", r.generated_at));

    s.push_str("## Executive Summary\n\n");
    s.push_str(&format!(
        "| Measure | Result |\n|---|---|\n| Overall completion | **{}%** |\n| Maturity level | **Level {}: {}** |\n| Deployment readiness | {} ({}) |\n| Process (PDD) coverage | {} |\n| SDD coverage | {} |\n| Exception coverage | {} |\n| Logging coverage | {} |\n| Security coverage | {} |\n| Naming compliance | {} |\n\n",
        r.score.overall_rounded,
        r.score.maturity.number(),
        r.score.maturity.label(),
        pct(r.deployment.readiness_pct),
        if r.deployment.ready { "ready" } else { "not ready" },
        cov(r, Category::PddCoverage),
        cov(r, Category::SddCoverage),
        cov(r, Category::ExceptionFramework),
        cov(r, Category::LoggingFramework),
        cov(r, Category::SecurityStandards),
        r.naming_compliance.map(pct).unwrap_or_else(|| "N/A".into()),
    ));

    s.push_str("## Solution\n\n");
    s.push_str(&format!(
        "- Name: {} ({})\n- Version: {}\n- Packaging: {}\n- Cloud flows: {}\n- Desktop flows: {}\n- Environment variables: {}\n- Connection references: {}\n- Custom components: {}\n- Files: {}\n\n",
        r.solution.name,
        r.solution.unique_name,
        r.solution.version,
        match r.solution.managed { Some(true) => "managed", Some(false) => "unmanaged", None => "unknown" },
        r.solution.cloud_flows,
        r.solution.pad_flows,
        r.solution.environment_variables,
        r.solution.connection_references,
        r.solution.custom_components,
        r.solution.total_files,
    ));

    s.push_str("## Completion Score\n\n");
    s.push_str(&score_table(r));
    s.push_str(&format!(
        "\nOverall completion: **{:.1}%** (weights over assessed categories: {:.0}% of the configured weight).\n\n",
        r.score.overall, r.score.assessed_weight_pct
    ));

    s.push_str("## Findings\n\n");
    let all: Vec<&Finding> = r.findings.iter().collect();
    s.push_str(&findings_table(&all));

    s.push_str("\n## Missing Components\n\n");
    let missing: Vec<&Finding> = r.findings.iter().filter(|f| f.severity >= Severity::High).collect();
    if missing.is_empty() {
        s.push_str("None at High or Critical severity.\n");
    } else {
        for f in missing {
            s.push_str(&format!("- {} ({})\n", f.title, f.scope));
        }
    }

    s.push_str("\n## Recommended Actions\n\n");
    if r.recommendations.is_empty() {
        s.push_str("None.\n");
    } else {
        for (i, rec) in r.recommendations.iter().enumerate() {
            s.push_str(&format!(
                "{}. **{}** [{}] - {} occurrence(s): {}\n",
                i + 1,
                rec.action,
                rec.severity.label(),
                rec.occurrences,
                rec.scopes.join(", ")
            ));
        }
    }

    s.push_str("\n## Deployment Readiness\n\n");
    s.push_str(&format!(
        "Readiness: **{}**. Verdict: **{}**.\n\n",
        pct(r.deployment.readiness_pct),
        if r.deployment.ready { "ready to deploy" } else { "not ready to deploy" }
    ));
    if !r.deployment.blockers.is_empty() {
        s.push_str("Blockers:\n\n");
        for b in &r.deployment.blockers {
            s.push_str(&format!("- {b}\n"));
        }
    }

    if !r.notes.is_empty() {
        s.push_str("\n## Assumptions and limitations\n\n");
        for n in &r.notes {
            s.push_str(&format!("- {n}\n"));
        }
    }
    s
}

pub fn compliance_report(r: &ReviewResult) -> String {
    let mut s = format!("# Compliance Report: {}\n\n", r.bot_name);
    s.push_str("Every control checked, grouped by standard. `PASS` means the requirement is met.\n\n");
    for cat in &r.categories {
        s.push_str(&format!("## {}\n\n", cat.category.label()));
        if !cat.applicable {
            s.push_str(&format!("Not assessed: {}.\n\n", cat.note));
            continue;
        }
        s.push_str(&format!(
            "{} of {} controls met ({}).\n\n",
            cat.implemented(),
            cat.required(),
            pct(cat.coverage().unwrap_or(0.0))
        ));
        s.push_str("| Result | Area | Where | Requirement | Detail |\n|---|---|---|---|---|\n");
        for c in &cat.controls {
            s.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                if c.passed { "PASS" } else { "FAIL" },
                md_cell(&c.area),
                md_cell(&c.scope),
                md_cell(&c.requirement),
                md_cell(&c.detail)
            ));
        }
        s.push('\n');
    }
    s
}

pub fn exception_analysis(r: &ReviewResult) -> String {
    let mut s = format!("# Exception Analysis: {}\n\n", r.bot_name);
    for (title, tag) in [
        ("Business Exception Analysis", ControlTag::BusinessException),
        ("Application Exception Analysis", ControlTag::ApplicationException),
    ] {
        s.push_str(&format!("## {title}\n\n"));
        let controls: Vec<&Control> = r
            .categories
            .iter()
            .flat_map(|c| c.controls.iter())
            .filter(|c| c.tag == tag)
            .collect();
        if controls.is_empty() {
            s.push_str("No controls of this type applied to this solution.\n\n");
            continue;
        }
        let met = controls.iter().filter(|c| c.passed).count();
        s.push_str(&format!(
            "{} of {} controls met ({}).\n\n",
            met,
            controls.len(),
            pct(met as f64 * 100.0 / controls.len() as f64)
        ));
        s.push_str("| Result | Control | Where | Detail |\n|---|---|---|---|\n");
        for c in controls {
            s.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                if c.passed { "PASS" } else { "FAIL" },
                md_cell(&c.requirement),
                md_cell(&c.scope),
                md_cell(&c.detail)
            ));
        }
        let gaps: Vec<&Finding> = r.findings.iter().filter(|f| f.tag == tag).collect();
        s.push_str("\nGaps and actions:\n\n");
        s.push_str(&findings_table(&gaps));
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::review;
    use crate::solution::{cloud::parse_cloud_flow, Solution};

    #[test]
    fn reports_render_with_findings() {
        let mut sol = Solution::default();
        sol.cloud_flows.push(parse_cloud_flow("F", "f.json", crate::solution::cloud::tests_sample()).unwrap());
        let r = review::run(&sol, None, None, &Config::default());
        let md = full_report(&r);
        assert!(md.contains("# Code Review Report"));
        assert!(md.contains("Overall completion"));
        assert!(compliance_report(&r).contains("PASS") || compliance_report(&r).contains("FAIL"));
        assert!(exception_analysis(&r).contains("Application Exception Analysis"));
    }
}

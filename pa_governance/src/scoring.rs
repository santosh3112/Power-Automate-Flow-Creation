//! Scoring Framework, Completion Calculation, Development Maturity Rating,
//! Findings / Recommended Actions, Deployment Readiness.
//!
//! Completion = sum(weight_i * coverage_i) / sum(weight_i), over categories
//! that are applicable to this solution. A category that cannot be assessed
//! (e.g. PAD Design for a cloud-only automation, or PDD Coverage when no PDD
//! was supplied) is excluded and its weight is redistributed proportionally,
//! so a solution is neither rewarded nor punished for something that does not
//! apply. The share of weight actually assessed is reported.

use crate::config::Config;
use crate::models::*;
use crate::solution::Solution;
use std::collections::BTreeMap;

pub fn calculate(categories: &[CategoryResult], cfg: &Config) -> ScoreCard {
    let total_weight = cfg.weights.total();
    let mut rows: Vec<CategoryScore> = Vec::new();
    let mut assessed_weight = 0.0;

    for cat in Category::WEIGHTED {
        let result = categories.iter().find(|c| c.category == cat);
        let weight = cfg.weights.for_category(cat);
        let coverage = result.and_then(|r| r.coverage());
        let applicable = coverage.is_some();
        if applicable {
            assessed_weight += weight;
        }
        rows.push(CategoryScore {
            category: cat,
            label: cat.label().to_string(),
            weight,
            applicable,
            required: result.map(|r| r.required()).unwrap_or(0),
            implemented: result.map(|r| r.implemented()).unwrap_or(0),
            coverage,
            effective_weight: 0.0,
            points: 0.0,
        });
    }

    let mut overall = 0.0;
    for row in &mut rows {
        if let Some(cov) = row.coverage {
            row.effective_weight = if assessed_weight > 0.0 {
                row.weight * 100.0 / assessed_weight
            } else {
                0.0
            };
            row.points = row.effective_weight * cov / 100.0;
            overall += row.points;
        }
    }
    let overall = overall.clamp(0.0, 100.0);
    let rounded = overall.round() as u32;
    ScoreCard {
        categories: rows,
        overall,
        overall_rounded: rounded,
        maturity: maturity(rounded, cfg),
        assessed_weight_pct: if total_weight > 0.0 {
            assessed_weight * 100.0 / total_weight
        } else {
            0.0
        },
    }
}

/// Level 1: 0-25, Level 2: 26-50, Level 3: 51-75, Level 4: 76-90, Level 5: 91-100.
pub fn maturity(score: u32, cfg: &Config) -> MaturityLevel {
    let b = cfg.maturity_upper_bounds;
    if score <= b[0] {
        MaturityLevel::Level1
    } else if score <= b[1] {
        MaturityLevel::Level2
    } else if score <= b[2] {
        MaturityLevel::Level3
    } else if score <= b[3] {
        MaturityLevel::Level4
    } else {
        MaturityLevel::Level5
    }
}

/// One finding per failed control; ids are stable within a run (`F-001`...).
pub fn findings(categories: &[CategoryResult]) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    for cat in categories {
        for c in cat.controls.iter().filter(|c| !c.passed) {
            out.push(Finding {
                id: String::new(),
                category: cat.category,
                severity: c.severity,
                scope: c.scope.clone(),
                title: c.finding_title(),
                detail: if c.detail.is_empty() {
                    c.requirement.clone()
                } else {
                    format!("{} ({})", c.requirement, c.detail)
                },
                recommendation: c.remediation.clone(),
                tag: c.tag,
            });
        }
    }
    out.sort_by(|a, b| b.severity.cmp(&a.severity));
    for (i, f) in out.iter_mut().enumerate() {
        f.id = format!("F-{:03}", i + 1);
    }
    out
}

/// De-duplicated recommended actions, most severe and most frequent first.
pub fn recommendations(findings: &[Finding]) -> Vec<Recommendation> {
    let mut map: BTreeMap<String, Recommendation> = BTreeMap::new();
    for f in findings {
        let e = map.entry(f.recommendation.clone()).or_insert_with(|| Recommendation {
            action: f.recommendation.clone(),
            severity: f.severity,
            occurrences: 0,
            scopes: Vec::new(),
        });
        e.occurrences += 1;
        e.severity = e.severity.max(f.severity);
        if !e.scopes.contains(&f.scope) && e.scopes.len() < 8 {
            e.scopes.push(f.scope.clone());
        }
    }
    let mut v: Vec<Recommendation> = map.into_values().collect();
    v.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.occurrences.cmp(&a.occurrences)));
    v
}

/// Deployment readiness (0-100) and blockers.
///
/// Readiness is the mean of the available signals:
/// * overall completion
/// * exception, logging and security coverage vs `min_category_coverage`
///   (each contributes its coverage, capped at 100)
/// * naming compliance
/// * managed-solution packaging
/// * no open Critical findings, flows turned on
///
/// Blockers are conditions that make the solution not ready regardless of the
/// percentage: any Critical finding, a missing Catch scope, literal credentials,
/// or an unmanaged solution when `require_managed` is set.
pub fn deployment(
    categories: &[CategoryResult],
    score: &ScoreCard,
    findings: &[Finding],
    naming: Option<f64>,
    solution: &Solution,
    cfg: &Config,
) -> DeploymentAssessment {
    let mut signals: Vec<f64> = vec![score.overall];
    let mut blockers: Vec<String> = Vec::new();
    let min = cfg.deployment.min_category_coverage;

    for cat in [Category::ExceptionFramework, Category::LoggingFramework, Category::SecurityStandards] {
        if let Some(c) = categories.iter().find(|c| c.category == cat).and_then(|c| c.coverage()) {
            signals.push(c.min(100.0));
            if c < min {
                blockers.push(format!("{} coverage {:.0}% is below the required {:.0}%", cat.label(), c, min));
            }
        }
    }
    if let Some(n) = naming {
        signals.push(n);
        if n < cfg.deployment.min_naming_compliance {
            blockers.push(format!(
                "Naming compliance {:.0}% is below the required {:.0}%",
                n, cfg.deployment.min_naming_compliance
            ));
        }
    }

    // Packaging: managed solution.
    match solution.manifest.managed {
        Some(true) => signals.push(100.0),
        Some(false) => {
            signals.push(if cfg.deployment.require_managed { 0.0 } else { 100.0 });
            if cfg.deployment.require_managed {
                blockers.push("Solution is exported unmanaged; promote to production as a managed solution".into());
            }
        }
        None => {}
    }

    // Open Critical findings.
    let critical: Vec<&Finding> = findings.iter().filter(|f| f.severity == Severity::Critical).collect();
    signals.push(if critical.is_empty() { 100.0 } else { 0.0 });
    for f in critical.iter().take(5) {
        blockers.push(format!("Critical: {} ({})", f.title, f.scope));
    }
    if critical.len() > 5 {
        blockers.push(format!("...and {} more Critical findings", critical.len() - 5));
    }

    // Flows turned on.
    let off = solution.cloud_flows.iter().filter(|f| f.activated == Some(false)).count();
    if off > 0 {
        blockers.push(format!("{off} cloud flow(s) are turned off"));
    }

    let readiness = if signals.is_empty() {
        0.0
    } else {
        signals.iter().sum::<f64>() / signals.len() as f64
    };
    DeploymentAssessment {
        readiness_pct: readiness,
        ready: blockers.is_empty() && readiness >= cfg.deployment.ready_threshold,
        blockers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(category: Category, passed: usize, total: usize) -> CategoryResult {
        let controls = (0..total)
            .map(|i| Control::new("a", format!("s{i}"), "r", i < passed, Severity::Medium, "fix"))
            .collect();
        CategoryResult::from_controls(category, controls, "n/a")
    }

    #[test]
    fn reproduces_the_requirement_example() {
        // PDD 95, SDD 90, Cloud 100, PAD 85, Exception 80, Logging 100, Security 100  => 92
        let cats = vec![
            cat(Category::PddCoverage, 95, 100),
            cat(Category::SddCoverage, 90, 100),
            cat(Category::CloudFlowDesign, 100, 100),
            cat(Category::PadDesign, 85, 100),
            cat(Category::ExceptionFramework, 80, 100),
            cat(Category::LoggingFramework, 100, 100),
            cat(Category::SecurityStandards, 100, 100),
        ];
        let s = calculate(&cats, &Config::default());
        assert_eq!(s.overall_rounded, 92);
        assert_eq!(s.maturity, MaturityLevel::Level5);
        assert_eq!(s.assessed_weight_pct, 100.0);
    }

    #[test]
    fn weight_is_redistributed_over_applicable_categories() {
        let cats = vec![
            cat(Category::CloudFlowDesign, 1, 1),
            CategoryResult::not_applicable(Category::PadDesign, "none"),
            cat(Category::ExceptionFramework, 0, 1),
        ];
        let s = calculate(&cats, &Config::default());
        // 15 and 15 of the assessed 30 -> 50% each; 100% * 50% + 0% * 50% = 50
        assert_eq!(s.overall_rounded, 50);
        assert!((s.assessed_weight_pct - 30.0).abs() < 1e-9);
    }

    #[test]
    fn nothing_assessed_scores_zero() {
        let s = calculate(&[], &Config::default());
        assert_eq!(s.overall_rounded, 0);
        assert_eq!(s.maturity, MaturityLevel::Level1);
    }

    #[test]
    fn maturity_boundaries() {
        let cfg = Config::default();
        for (score, level) in [(0, 1), (25, 1), (26, 2), (50, 2), (51, 3), (75, 3), (76, 4), (90, 4), (91, 5), (100, 5)] {
            assert_eq!(maturity(score, &cfg).number(), level, "score {score}");
        }
    }

    #[test]
    fn findings_are_sorted_and_recommendations_deduplicated() {
        let mut a = Control::new("x", "A", "r", false, Severity::Low, "same fix");
        let mut b = Control::new("x", "B", "r", false, Severity::Critical, "same fix");
        a.title = None;
        b.title = Some("bad".into());
        let cats = vec![CategoryResult::from_controls(Category::CloudFlowDesign, vec![a, b], "")];
        let f = findings(&cats);
        assert_eq!(f[0].severity, Severity::Critical);
        assert_eq!(f[0].id, "F-001");
        let r = recommendations(&f);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].occurrences, 2);
        assert_eq!(r[0].severity, Severity::Critical);
    }
}

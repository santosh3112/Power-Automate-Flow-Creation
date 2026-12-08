//! Executive Summary in the shape shown in the requirement:
//!
//! ```json
//! { "BotName": "...", "ProcessCoverage": "95%", "ExceptionCoverage": "80%",
//!   "LoggingCoverage": "100%", "OverallCompletion": "92%", "MaturityLevel": "Production Ready" }
//! ```
//!
//! Categories that were not assessed are reported as `"N/A"` rather than `0%`.

use crate::models::*;
use crate::util::pct;
use serde_json::{json, Map, Value};

pub fn cov(result: &ReviewResult, c: Category) -> String {
    result.coverage(c).map(pct).unwrap_or_else(|| "N/A".into())
}

pub fn executive_summary(result: &ReviewResult) -> Value {
    let mut m = Map::new();
    m.insert("BotName".into(), json!(result.bot_name));
    m.insert("ProcessCoverage".into(), json!(cov(result, Category::PddCoverage)));
    m.insert("SddCoverage".into(), json!(cov(result, Category::SddCoverage)));
    m.insert("CloudFlowCoverage".into(), json!(cov(result, Category::CloudFlowDesign)));
    m.insert("PadCoverage".into(), json!(cov(result, Category::PadDesign)));
    m.insert("ExceptionCoverage".into(), json!(cov(result, Category::ExceptionFramework)));
    m.insert("LoggingCoverage".into(), json!(cov(result, Category::LoggingFramework)));
    m.insert("SecurityCoverage".into(), json!(cov(result, Category::SecurityStandards)));
    m.insert("OverallCompletion".into(), json!(format!("{}%", result.score.overall_rounded)));
    m.insert(
        "MaturityLevel".into(),
        json!(result.score.maturity.label()),
    );
    m.insert("MaturityLevelNumber".into(), json!(result.score.maturity.number()));
    m.insert(
        "DeploymentReadiness".into(),
        json!(pct(result.deployment.readiness_pct)),
    );
    m.insert("ReadyForDeployment".into(), json!(result.deployment.ready));
    m.insert("AssessedWeight".into(), json!(pct(result.score.assessed_weight_pct)));
    m.insert("GeneratedAt".into(), json!(result.generated_at));
    Value::Object(m)
}

pub fn executive_summary_json(result: &ReviewResult) -> String {
    serde_json::to_string_pretty(&executive_summary(result)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::review;
    use crate::solution::Solution;

    #[test]
    fn summary_uses_na_for_unassessed() {
        let sol = Solution::default();
        let r = review::run(&sol, None, None, &Config::default());
        let v = executive_summary(&r);
        assert_eq!(v["ProcessCoverage"], "N/A");
        assert_eq!(v["OverallCompletion"], "0%");
        assert_eq!(v["MaturityLevel"], "Initial Development");
    }
}

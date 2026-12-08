//! Configurable standards: scoring weights, maturity bands, naming rules.
//!
//! Defaults reproduce the weights and maturity bands in the requirement.
//! Run `pa-governance init-config` to write them to a JSON file you can edit.

use crate::models::Category;
use crate::util::read_text_lossy;
use anyhow::{bail, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Weights {
    pub pdd_coverage: f64,
    pub sdd_coverage: f64,
    pub cloud_flow_design: f64,
    pub pad_design: f64,
    pub exception_framework: f64,
    pub logging_framework: f64,
    pub security_standards: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Weights {
            pdd_coverage: 25.0,
            sdd_coverage: 15.0,
            cloud_flow_design: 15.0,
            pad_design: 15.0,
            exception_framework: 15.0,
            logging_framework: 10.0,
            security_standards: 5.0,
        }
    }
}

impl Weights {
    pub fn for_category(&self, category: Category) -> f64 {
        match category {
            Category::PddCoverage => self.pdd_coverage,
            Category::SddCoverage => self.sdd_coverage,
            Category::CloudFlowDesign => self.cloud_flow_design,
            Category::PadDesign => self.pad_design,
            Category::ExceptionFramework => self.exception_framework,
            Category::LoggingFramework => self.logging_framework,
            Category::SecurityStandards => self.security_standards,
            Category::NamingStandards | Category::DeploymentReadiness => 0.0,
        }
    }

    pub fn total(&self) -> f64 {
        Category::WEIGHTED
            .iter()
            .map(|c| self.for_category(*c))
            .sum()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NamingConfig {
    /// Dataverse schema name: publisher prefix + underscore + name.
    pub env_var_pattern: String,
    /// PAD subflow names.
    pub pad_subflow_pattern: String,
    /// Auto-generated action names that count as "not descriptive".
    pub default_action_pattern: String,
    /// Flow names that are placeholders.
    pub placeholder_flow_pattern: String,
    /// Minimum share of actions with descriptive names (0-1).
    pub min_descriptive_action_ratio: f64,
}

impl Default for NamingConfig {
    fn default() -> Self {
        NamingConfig {
            env_var_pattern: r"^[a-z][a-z0-9]{1,7}_[A-Za-z0-9_]+$".into(),
            pad_subflow_pattern: r"^[A-Z][A-Za-z0-9_]*$".into(),
            default_action_pattern: r"(?i)^(compose|condition|apply_to_each|scope|switch|terminate|initialize_variable|set_variable|append_to_(string|array)_variable|increment_variable|send_an_email(_\(v2\))?|parse_json|get_items?|create_item|update_item|delete_item|http|delay|do_until|select|filter_array|respond_to_a_powerapp_or_flow|run_a_child_flow|data_operations)(_\d+)?$".into(),
            placeholder_flow_pattern: r"(?i)^(untitled|new flow|flow|copy of .*|test\d*|my flow|temp\d*)$".into(),
            min_descriptive_action_ratio: 0.9,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DeploymentConfig {
    /// Minimum coverage (%) required of exception, logging and security categories.
    pub min_category_coverage: f64,
    /// Minimum naming compliance (%).
    pub min_naming_compliance: f64,
    /// Production deployments are expected to use a managed solution.
    pub require_managed: bool,
    /// Minimum readiness (%) to report "ready".
    pub ready_threshold: f64,
}

impl Default for DeploymentConfig {
    fn default() -> Self {
        DeploymentConfig {
            min_category_coverage: 80.0,
            min_naming_compliance: 80.0,
            require_managed: true,
            ready_threshold: 90.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub weights: Weights,
    /// Upper bounds (inclusive, whole percent) of maturity levels 1-4.
    pub maturity_upper_bounds: [u32; 4],
    /// Fraction of a step's significant words that must be found in the
    /// solution for the step to count as implemented.
    pub step_match_ratio: f64,
    /// Default publisher prefix used when generating SDDs and templates.
    pub publisher_prefix: String,
    /// Retry attempts documented in generated frameworks and templates.
    pub max_retry_count: u32,
    pub naming: NamingConfig,
    pub deployment: DeploymentConfig,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            weights: Weights::default(),
            maturity_upper_bounds: [25, 50, 75, 90],
            step_match_ratio: 0.5,
            publisher_prefix: "pa".into(),
            max_retry_count: 3,
            naming: NamingConfig::default(),
            deployment: DeploymentConfig::default(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Config> {
        let text = read_text_lossy(path)?;
        let cfg: Config = serde_json::from_str(&text)
            .with_context(|| format!("parsing config {}", path.display()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<()> {
        for c in Category::WEIGHTED {
            let w = self.weights.for_category(c);
            if w < 0.0 || !w.is_finite() {
                bail!("weight for {} must be a non-negative number", c.label());
            }
        }
        if self.weights.total() <= 0.0 {
            bail!("at least one scoring weight must be greater than zero");
        }
        let b = self.maturity_upper_bounds;
        if !(b[0] < b[1] && b[1] < b[2] && b[2] < b[3] && b[3] < 100) {
            bail!("maturity_upper_bounds must be strictly increasing and below 100");
        }
        if !(0.0..=1.0).contains(&self.step_match_ratio) || self.step_match_ratio == 0.0 {
            bail!("step_match_ratio must be in (0, 1]");
        }
        for (name, pattern) in [
            ("naming.env_var_pattern", &self.naming.env_var_pattern),
            ("naming.pad_subflow_pattern", &self.naming.pad_subflow_pattern),
            ("naming.default_action_pattern", &self.naming.default_action_pattern),
            ("naming.placeholder_flow_pattern", &self.naming.placeholder_flow_pattern),
        ] {
            Regex::new(pattern).with_context(|| format!("{name} is not a valid regex"))?;
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_sum_to_100() {
        let cfg = Config::default();
        cfg.validate().unwrap();
        assert_eq!(cfg.weights.total(), 100.0);
    }

    #[test]
    fn partial_json_falls_back_to_defaults() {
        let cfg: Config = serde_json::from_str(r#"{"weights":{"pdd_coverage":40}}"#).unwrap();
        assert_eq!(cfg.weights.pdd_coverage, 40.0);
        assert_eq!(cfg.weights.sdd_coverage, 15.0);
    }
}

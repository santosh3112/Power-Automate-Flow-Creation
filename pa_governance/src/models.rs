//! Shared domain model: design documents, controls, findings, scores.

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Design documents
// ---------------------------------------------------------------------------

/// Parsed Process Definition Document.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Pdd {
    pub process_name: String,
    pub description: String,
    pub trigger: Option<String>,
    pub systems: Vec<String>,
    pub steps: Vec<String>,
    pub business_rules: Vec<String>,
    pub business_exceptions: Vec<String>,
    pub application_exceptions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepKind {
    Approval,
    Notification,
    Api,
    Desktop,
    Data,
}

impl StepKind {
    pub fn label(&self) -> &'static str {
        match self {
            StepKind::Approval => "Approval",
            StepKind::Notification => "Notification",
            StepKind::Api => "API Integration",
            StepKind::Desktop => "Desktop / UI",
            StepKind::Data => "Data Processing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComponentKind {
    CloudFlow,
    PadFlow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentSpec {
    pub name: String,
    pub kind: ComponentKind,
    pub role: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepSpec {
    pub id: u32,
    pub text: String,
    pub kind: StepKind,
    pub component: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvVarSpec {
    pub schema_name: String,
    pub var_type: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnRefSpec {
    pub logical_name: String,
    /// Connector id fragment, e.g. `shared_office365`.
    pub connector: String,
    pub purpose: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExceptionCategory {
    Business,
    Application,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExceptionEntry {
    pub code: String,
    pub category: ExceptionCategory,
    pub description: String,
    pub handling: String,
    pub retry: bool,
    pub notify: bool,
}

/// Software Design Document (machine readable; `sdd.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Sdd {
    pub process_name: String,
    pub version: String,
    pub generated_at: String,
    pub publisher_prefix: String,
    pub overview: String,
    pub trigger: String,
    pub systems: Vec<String>,
    pub components: Vec<ComponentSpec>,
    pub steps: Vec<StepSpec>,
    pub business_rules: Vec<String>,
    pub environment_variables: Vec<EnvVarSpec>,
    pub connection_references: Vec<ConnRefSpec>,
    pub exception_matrix: Vec<ExceptionEntry>,
    pub logging_events: Vec<String>,
}

// ---------------------------------------------------------------------------
// Review: controls, categories, findings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn label(&self) -> &'static str {
        match self {
            Severity::Low => "Low",
            Severity::Medium => "Medium",
            Severity::High => "High",
            Severity::Critical => "Critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Category {
    PddCoverage,
    SddCoverage,
    CloudFlowDesign,
    PadDesign,
    ExceptionFramework,
    LoggingFramework,
    SecurityStandards,
    /// Reported, but carries no weight in the completion score.
    NamingStandards,
    /// Reported, but carries no weight in the completion score.
    DeploymentReadiness,
}

impl Category {
    pub const WEIGHTED: [Category; 7] = [
        Category::PddCoverage,
        Category::SddCoverage,
        Category::CloudFlowDesign,
        Category::PadDesign,
        Category::ExceptionFramework,
        Category::LoggingFramework,
        Category::SecurityStandards,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Category::PddCoverage => "PDD Coverage",
            Category::SddCoverage => "SDD Coverage",
            Category::CloudFlowDesign => "Cloud Flow Design",
            Category::PadDesign => "PAD Design",
            Category::ExceptionFramework => "Exception Framework",
            Category::LoggingFramework => "Logging Framework",
            Category::SecurityStandards => "Security Standards",
            Category::NamingStandards => "Naming Standards",
            Category::DeploymentReadiness => "Deployment Readiness",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlTag {
    General,
    BusinessException,
    ApplicationException,
}

/// One verifiable requirement ("Required Controls = 10, Implemented = 8").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Control {
    pub area: String,
    pub scope: String,
    pub requirement: String,
    pub passed: bool,
    pub severity: Severity,
    pub remediation: String,
    pub detail: String,
    pub tag: ControlTag,
    pub title: Option<String>,
}

impl Control {
    pub fn new(
        area: impl Into<String>,
        scope: impl Into<String>,
        requirement: impl Into<String>,
        passed: bool,
        severity: Severity,
        remediation: impl Into<String>,
    ) -> Self {
        Control {
            area: area.into(),
            scope: scope.into(),
            requirement: requirement.into(),
            passed,
            severity,
            remediation: remediation.into(),
            detail: String::new(),
            tag: ControlTag::General,
            title: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn tag(mut self, tag: ControlTag) -> Self {
        self.tag = tag;
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Headline used when this control is not met.
    pub fn finding_title(&self) -> String {
        match &self.title {
            Some(t) => t.clone(),
            None => format!("{} missing in {}", self.area, self.scope),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryResult {
    pub category: Category,
    pub applicable: bool,
    pub note: String,
    pub controls: Vec<Control>,
}

impl CategoryResult {
    pub fn not_applicable(category: Category, note: impl Into<String>) -> Self {
        CategoryResult {
            category,
            applicable: false,
            note: note.into(),
            controls: Vec::new(),
        }
    }

    /// Applicable when at least one control exists; otherwise N/A with `na_note`.
    pub fn from_controls(category: Category, controls: Vec<Control>, na_note: &str) -> Self {
        if controls.is_empty() {
            Self::not_applicable(category, na_note)
        } else {
            CategoryResult {
                category,
                applicable: true,
                note: String::new(),
                controls,
            }
        }
    }

    pub fn required(&self) -> u32 {
        self.controls.len() as u32
    }

    pub fn implemented(&self) -> u32 {
        self.controls.iter().filter(|c| c.passed).count() as u32
    }

    /// Coverage in percent, or `None` when the category is not applicable.
    pub fn coverage(&self) -> Option<f64> {
        if !self.applicable || self.controls.is_empty() {
            None
        } else {
            Some(self.implemented() as f64 * 100.0 / self.required() as f64)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub category: Category,
    pub severity: Severity,
    pub scope: String,
    pub title: String,
    pub detail: String,
    pub recommendation: String,
    pub tag: ControlTag,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recommendation {
    pub action: String,
    pub severity: Severity,
    pub occurrences: usize,
    pub scopes: Vec<String>,
}

// ---------------------------------------------------------------------------
// Scoring
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaturityLevel {
    Level1,
    Level2,
    Level3,
    Level4,
    Level5,
}

impl MaturityLevel {
    pub fn number(&self) -> u8 {
        match self {
            MaturityLevel::Level1 => 1,
            MaturityLevel::Level2 => 2,
            MaturityLevel::Level3 => 3,
            MaturityLevel::Level4 => 4,
            MaturityLevel::Level5 => 5,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            MaturityLevel::Level1 => "Initial Development",
            MaturityLevel::Level2 => "Partially Implemented",
            MaturityLevel::Level3 => "Ready For SIT",
            MaturityLevel::Level4 => "Ready For UAT",
            MaturityLevel::Level5 => "Production Ready",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryScore {
    pub category: Category,
    pub label: String,
    pub weight: f64,
    pub applicable: bool,
    pub required: u32,
    pub implemented: u32,
    pub coverage: Option<f64>,
    /// Weight actually applied after re-normalising over applicable categories.
    pub effective_weight: f64,
    pub points: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreCard {
    pub categories: Vec<CategoryScore>,
    pub overall: f64,
    pub overall_rounded: u32,
    pub maturity: MaturityLevel,
    /// Share of the configured weight that could be assessed (0-100).
    pub assessed_weight_pct: f64,
}

impl ScoreCard {
    pub fn coverage_of(&self, category: Category) -> Option<f64> {
        self.categories
            .iter()
            .find(|c| c.category == category)
            .and_then(|c| c.coverage)
    }
}

// ---------------------------------------------------------------------------
// Review result
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SolutionSummary {
    pub name: String,
    pub unique_name: String,
    pub version: String,
    pub managed: Option<bool>,
    pub cloud_flows: usize,
    pub pad_flows: usize,
    pub environment_variables: usize,
    pub connection_references: usize,
    pub custom_components: usize,
    pub total_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentAssessment {
    pub readiness_pct: f64,
    pub ready: bool,
    pub blockers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewResult {
    pub bot_name: String,
    pub generated_at: String,
    pub solution: SolutionSummary,
    pub categories: Vec<CategoryResult>,
    pub score: ScoreCard,
    pub findings: Vec<Finding>,
    pub recommendations: Vec<Recommendation>,
    pub deployment: DeploymentAssessment,
    /// Naming-standard compliance, 0-100 (None when nothing to check).
    pub naming_compliance: Option<f64>,
    /// Assumptions and limitations that affect how far the score can be trusted.
    pub notes: Vec<String>,
}

impl ReviewResult {
    pub fn category(&self, category: Category) -> Option<&CategoryResult> {
        self.categories.iter().find(|c| c.category == category)
    }

    pub fn coverage(&self, category: Category) -> Option<f64> {
        self.category(category).and_then(|c| c.coverage())
    }
}

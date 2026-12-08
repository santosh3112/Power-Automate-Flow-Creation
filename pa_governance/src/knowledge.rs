//! Maintain enhancement history and incident history; build a long-term
//! knowledge repository for all automation processes.
//!
//! Storage is plain files under a repository directory (default
//! `knowledge_repo/`), one folder per process:
//!
//! ```text
//! knowledge_repo/
//!   index.md                         all processes, latest score
//!   <process-slug>/
//!     profile.json                   latest SDD summary + review snapshot
//!     reviews.jsonl                  one line per review run (score history)
//!     enhancements.jsonl             one line per enhancement
//!     incidents.jsonl                one line per incident
//!     README.md                      human-readable history
//! ```
//!
//! JSON Lines is append-only, diff-friendly and cannot corrupt earlier
//! records if a write is interrupted.

use crate::models::*;
use crate::util::{md_cell, now_iso, slugify, write_text};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewRecord {
    pub at: String,
    pub solution_version: String,
    pub overall: u32,
    pub maturity: u8,
    pub maturity_label: String,
    pub deployment_readiness: u32,
    pub findings: usize,
    pub critical_findings: usize,
    pub pdd: Option<u32>,
    pub sdd: Option<u32>,
    pub exception: Option<u32>,
    pub logging: Option<u32>,
    pub security: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnhancementRecord {
    pub at: String,
    pub id: String,
    pub title: String,
    pub description: String,
    pub requested_by: String,
    pub status: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncidentRecord {
    pub at: String,
    pub id: String,
    pub title: String,
    pub severity: String,
    pub description: String,
    pub root_cause: String,
    pub resolution: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub process_name: String,
    pub slug: String,
    pub updated_at: String,
    pub systems: Vec<String>,
    pub components: Vec<String>,
    pub business_exceptions: Vec<String>,
    pub application_exceptions: Vec<String>,
    pub latest_review: Option<ReviewRecord>,
}

pub struct Repository {
    root: PathBuf,
}

fn pct_opt(v: Option<f64>) -> Option<u32> {
    v.map(|x| x.round() as u32)
}

impl Repository {
    pub fn open(root: &Path) -> Result<Repository> {
        fs::create_dir_all(root).with_context(|| format!("creating {}", root.display()))?;
        Ok(Repository { root: root.to_path_buf() })
    }

    fn dir(&self, process: &str) -> PathBuf {
        self.root.join(slugify(process))
    }

    fn append<T: Serialize>(&self, process: &str, file: &str, record: &T) -> Result<()> {
        let dir = self.dir(process);
        fs::create_dir_all(&dir)?;
        let path = dir.join(file);
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        writeln!(f, "{}", serde_json::to_string(record)?)?;
        Ok(())
    }

    fn read<T: for<'de> Deserialize<'de>>(&self, process: &str, file: &str) -> Vec<T> {
        let path = self.dir(process).join(file);
        let Ok(text) = fs::read_to_string(&path) else {
            return Vec::new();
        };
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    fn next_id(&self, process: &str, file: &str, prefix: &str) -> String {
        let n = fs::read_to_string(self.dir(process).join(file))
            .map(|t| t.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0);
        format!("{prefix}-{:03}", n + 1)
    }

    // -- reviews --------------------------------------------------------

    pub fn record_review(&self, result: &ReviewResult, sdd: Option<&Sdd>, pdd: Option<&Pdd>) -> Result<ReviewRecord> {
        let rec = ReviewRecord {
            at: result.generated_at.clone(),
            solution_version: result.solution.version.clone(),
            overall: result.score.overall_rounded,
            maturity: result.score.maturity.number(),
            maturity_label: result.score.maturity.label().into(),
            deployment_readiness: result.deployment.readiness_pct.round() as u32,
            findings: result.findings.len(),
            critical_findings: result.findings.iter().filter(|f| f.severity == Severity::Critical).count(),
            pdd: pct_opt(result.coverage(Category::PddCoverage)),
            sdd: pct_opt(result.coverage(Category::SddCoverage)),
            exception: pct_opt(result.coverage(Category::ExceptionFramework)),
            logging: pct_opt(result.coverage(Category::LoggingFramework)),
            security: pct_opt(result.coverage(Category::SecurityStandards)),
        };
        self.append(&result.bot_name, "reviews.jsonl", &rec)?;
        self.write_profile(&result.bot_name, sdd, pdd, Some(rec.clone()))?;
        self.refresh(&result.bot_name)?;
        Ok(rec)
    }

    /// Store the design side (called by `design`).
    pub fn record_design(&self, sdd: &Sdd, pdd: Option<&Pdd>) -> Result<()> {
        let latest = self.profile(&sdd.process_name).and_then(|p| p.latest_review);
        self.write_profile(&sdd.process_name, Some(sdd), pdd, latest)?;
        self.refresh(&sdd.process_name)
    }

    fn write_profile(&self, process: &str, sdd: Option<&Sdd>, pdd: Option<&Pdd>, latest: Option<ReviewRecord>) -> Result<()> {
        let previous = self.profile(process);
        let profile = Profile {
            process_name: process.to_string(),
            slug: slugify(process),
            updated_at: now_iso(),
            systems: sdd
                .map(|s| s.systems.clone())
                .or_else(|| pdd.map(|p| p.systems.clone()))
                .or_else(|| previous.as_ref().map(|p| p.systems.clone()))
                .unwrap_or_default(),
            components: sdd
                .map(|s| s.components.iter().map(|c| c.name.clone()).collect())
                .or_else(|| previous.as_ref().map(|p| p.components.clone()))
                .unwrap_or_default(),
            business_exceptions: sdd
                .map(|s| s.exception_matrix.iter().filter(|e| e.category == ExceptionCategory::Business).map(|e| e.description.clone()).collect())
                .or_else(|| previous.as_ref().map(|p| p.business_exceptions.clone()))
                .unwrap_or_default(),
            application_exceptions: sdd
                .map(|s| s.exception_matrix.iter().filter(|e| e.category == ExceptionCategory::Application).map(|e| e.description.clone()).collect())
                .or_else(|| previous.as_ref().map(|p| p.application_exceptions.clone()))
                .unwrap_or_default(),
            latest_review: latest.or_else(|| previous.and_then(|p| p.latest_review)),
        };
        let dir = self.dir(process);
        write_text(&dir.join("profile.json"), &serde_json::to_string_pretty(&profile)?)
    }

    pub fn profile(&self, process: &str) -> Option<Profile> {
        let text = fs::read_to_string(self.dir(process).join("profile.json")).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn reviews(&self, process: &str) -> Vec<ReviewRecord> {
        self.read(process, "reviews.jsonl")
    }

    // -- enhancements ---------------------------------------------------

    pub fn add_enhancement(&self, process: &str, title: &str, description: &str, requested_by: &str, status: &str, version: &str) -> Result<EnhancementRecord> {
        if title.trim().is_empty() {
            bail!("enhancement title must not be empty");
        }
        let rec = EnhancementRecord {
            at: now_iso(),
            id: self.next_id(process, "enhancements.jsonl", "ENH"),
            title: title.trim().into(),
            description: description.trim().into(),
            requested_by: requested_by.trim().into(),
            status: status.trim().into(),
            version: version.trim().into(),
        };
        self.append(process, "enhancements.jsonl", &rec)?;
        self.refresh(process)?;
        Ok(rec)
    }

    pub fn enhancements(&self, process: &str) -> Vec<EnhancementRecord> {
        self.read(process, "enhancements.jsonl")
    }

    // -- incidents ------------------------------------------------------

    pub fn add_incident(&self, process: &str, title: &str, severity: &str, description: &str, root_cause: &str, resolution: &str, status: &str) -> Result<IncidentRecord> {
        if title.trim().is_empty() {
            bail!("incident title must not be empty");
        }
        let rec = IncidentRecord {
            at: now_iso(),
            id: self.next_id(process, "incidents.jsonl", "INC"),
            title: title.trim().into(),
            severity: severity.trim().into(),
            description: description.trim().into(),
            root_cause: root_cause.trim().into(),
            resolution: resolution.trim().into(),
            status: status.trim().into(),
        };
        self.append(process, "incidents.jsonl", &rec)?;
        self.refresh(process)?;
        Ok(rec)
    }

    pub fn incidents(&self, process: &str) -> Vec<IncidentRecord> {
        self.read(process, "incidents.jsonl")
    }

    // -- listing / rendering --------------------------------------------

    pub fn processes(&self) -> Vec<Profile> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(&self.root) {
            for e in rd.flatten() {
                if e.path().is_dir() {
                    if let Ok(t) = fs::read_to_string(e.path().join("profile.json")) {
                        if let Ok(p) = serde_json::from_str::<Profile>(&t) {
                            out.push(p);
                        }
                    }
                }
            }
        }
        out.sort_by(|a, b| a.process_name.cmp(&b.process_name));
        out
    }

    /// Rewrite the per-process README and the repository index.
    pub fn refresh(&self, process: &str) -> Result<()> {
        let dir = self.dir(process);
        write_text(&dir.join("README.md"), &self.process_markdown(process))?;
        write_text(&self.root.join("index.md"), &self.index_markdown())
    }

    pub fn process_markdown(&self, process: &str) -> String {
        let mut s = format!("# {process}\n\n");
        if let Some(p) = self.profile(process) {
            s.push_str(&format!("Last updated {}\n\n", p.updated_at));
            if !p.systems.is_empty() {
                s.push_str(&format!("Systems: {}\n\n", p.systems.join(", ")));
            }
            if !p.components.is_empty() {
                s.push_str(&format!("Components: {}\n\n", p.components.join(", ")));
            }
        }
        let reviews = self.reviews(process);
        s.push_str("## Review history\n\n");
        if reviews.is_empty() {
            s.push_str("No reviews recorded.\n\n");
        } else {
            s.push_str("| Date | Version | Completion | Maturity | Deploy | Findings | Critical |\n|---|---|---|---|---|---|---|\n");
            for r in reviews.iter().rev() {
                s.push_str(&format!(
                    "| {} | {} | {}% | L{} {} | {}% | {} | {} |\n",
                    r.at, md_cell(&r.solution_version), r.overall, r.maturity, r.maturity_label, r.deployment_readiness, r.findings, r.critical_findings
                ));
            }
            if reviews.len() >= 2 {
                let first = &reviews[reviews.len() - 2];
                let last = &reviews[reviews.len() - 1];
                s.push_str(&format!(
                    "\nChange since the previous review: {:+} points of completion, {:+} findings.\n",
                    last.overall as i32 - first.overall as i32,
                    last.findings as i32 - first.findings as i32
                ));
            }
            s.push('\n');
        }
        s.push_str("## Enhancement history\n\n");
        let enh = self.enhancements(process);
        if enh.is_empty() {
            s.push_str("None recorded.\n\n");
        } else {
            s.push_str("| ID | Date | Title | Status | Version | Requested by |\n|---|---|---|---|---|---|\n");
            for e in enh.iter().rev() {
                s.push_str(&format!("| {} | {} | {} | {} | {} | {} |\n", e.id, e.at, md_cell(&e.title), md_cell(&e.status), md_cell(&e.version), md_cell(&e.requested_by)));
            }
            s.push('\n');
        }
        s.push_str("## Incident history\n\n");
        let inc = self.incidents(process);
        if inc.is_empty() {
            s.push_str("None recorded.\n");
        } else {
            s.push_str("| ID | Date | Title | Severity | Status | Root cause | Resolution |\n|---|---|---|---|---|---|---|\n");
            for i in inc.iter().rev() {
                s.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | {} |\n",
                    i.id, i.at, md_cell(&i.title), md_cell(&i.severity), md_cell(&i.status), md_cell(&i.root_cause), md_cell(&i.resolution)
                ));
            }
        }
        s
    }

    pub fn index_markdown(&self) -> String {
        let mut s = String::from("# Automation Knowledge Repository\n\n| Process | Completion | Maturity | Reviews | Enhancements | Incidents | Updated |\n|---|---|---|---|---|---|---|\n");
        for p in self.processes() {
            let (completion, maturity) = match &p.latest_review {
                Some(r) => (format!("{}%", r.overall), format!("L{} {}", r.maturity, r.maturity_label)),
                None => ("-".into(), "not reviewed".into()),
            };
            s.push_str(&format!(
                "| [{}]({}/README.md) | {} | {} | {} | {} | {} | {} |\n",
                md_cell(&p.process_name),
                p.slug,
                completion,
                maturity,
                self.reviews(&p.process_name).len(),
                self.enhancements(&p.process_name).len(),
                self.incidents(&p.process_name).len(),
                p.updated_at
            ));
        }
        s
    }

    /// Case-insensitive keyword search across all history of all processes.
    pub fn search(&self, query: &str) -> Vec<String> {
        let q = query.to_ascii_lowercase();
        let mut hits = Vec::new();
        for p in self.processes() {
            let name = &p.process_name;
            for e in self.enhancements(name) {
                let hay = format!("{} {} {}", e.title, e.description, e.status).to_ascii_lowercase();
                if hay.contains(&q) {
                    hits.push(format!("{name}: enhancement {} - {}", e.id, e.title));
                }
            }
            for i in self.incidents(name) {
                let hay = format!("{} {} {} {}", i.title, i.description, i.root_cause, i.resolution).to_ascii_lowercase();
                if hay.contains(&q) {
                    hits.push(format!("{name}: incident {} - {} (resolution: {})", i.id, i.title, i.resolution));
                }
            }
            let hay = format!("{} {} {}", p.systems.join(" "), p.business_exceptions.join(" "), p.application_exceptions.join(" ")).to_ascii_lowercase();
            if hay.contains(&q) || name.to_ascii_lowercase().contains(&q) {
                hits.push(format!("{name}: process profile"));
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::review;
    use crate::solution::{cloud::parse_cloud_flow, Solution};

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("pa_gov_test_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn history_round_trip_and_search() {
        let root = tmp("repo");
        let repo = Repository::open(&root).unwrap();
        let mut sol = Solution::default();
        sol.cloud_flows.push(parse_cloud_flow("F", "f.json", crate::solution::cloud::tests_sample()).unwrap());
        let mut r = review::run(&sol, None, None, &Config::default());
        r.bot_name = "Invoice Processing".into();
        repo.record_review(&r, None, None).unwrap();
        repo.record_review(&r, None, None).unwrap();
        let e = repo.add_enhancement("Invoice Processing", "Add duplicate check", "check PO number", "AP team", "Planned", "1.1").unwrap();
        assert_eq!(e.id, "ENH-001");
        let i = repo.add_incident("Invoice Processing", "SAP timeout", "High", "login hangs", "SAP patch", "retry added", "Closed").unwrap();
        assert_eq!(i.id, "INC-001");
        assert_eq!(repo.reviews("Invoice Processing").len(), 2);
        assert_eq!(repo.search("timeout").len(), 1);
        assert!(repo.search("duplicate").iter().any(|h| h.contains("ENH-001")));
        let readme = fs::read_to_string(root.join("invoice-processing").join("README.md")).unwrap();
        assert!(readme.contains("SAP timeout") && readme.contains("Add duplicate check"));
        assert!(fs::read_to_string(root.join("index.md")).unwrap().contains("Invoice Processing"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_titles_are_rejected() {
        let root = tmp("empty");
        let repo = Repository::open(&root).unwrap();
        assert!(repo.add_incident("X", " ", "High", "", "", "", "Open").is_err());
        assert!(repo.add_enhancement("X", "", "", "", "Planned", "").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}

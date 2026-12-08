//! AI Review Report: Executive Summary (JSON), full report (JSON),
//! Code Review / Compliance / Exception reports (Markdown), Visual Dashboard (HTML).

pub mod dashboard;
pub mod markdown;
pub mod summary;

use crate::models::ReviewResult;
use crate::util::{slugify, write_text};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Write every review output; returns the files written.
pub fn write_all(result: &ReviewResult, out_dir: &Path) -> Result<Vec<PathBuf>> {
    let dir = out_dir.join(slugify(&result.bot_name));
    let mut files = Vec::new();
    let mut emit = |name: &str, content: String| -> Result<()> {
        let p = dir.join(name);
        write_text(&p, &content)?;
        files.push(p);
        Ok(())
    };
    emit("executive_summary.json", summary::executive_summary_json(result))?;
    emit("review_result.json", serde_json::to_string_pretty(result)?)?;
    emit("review_report.md", markdown::full_report(result))?;
    emit("compliance_report.md", markdown::compliance_report(result))?;
    emit("exception_analysis.md", markdown::exception_analysis(result))?;
    emit("dashboard.html", dashboard::html(result))?;
    Ok(files)
}

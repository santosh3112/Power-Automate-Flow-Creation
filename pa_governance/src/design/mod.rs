//! Design Mode: PDD in, design artefact set out.
//!
//! Each artefact lives in its own module (named after its heading in the
//! requirement) and this module writes them to the output folder.

pub mod architecture;
pub mod exception_matrix;
pub mod flowcharts;
pub mod framework;
pub mod sdd;
pub mod templates;

use crate::config::Config;
use crate::models::{Pdd, Sdd};
use crate::util::{slugify, write_text};
use anyhow::Result;
use std::path::{Path, PathBuf};

pub struct DesignOutput {
    pub sdd: Sdd,
    pub files: Vec<PathBuf>,
}

fn mermaid_doc(title: &str, diagram: &str) -> String {
    format!("# {title}\n\n```mermaid\n{diagram}```\n")
}

pub fn run(pdd: &Pdd, cfg: &Config, out_dir: &Path) -> Result<DesignOutput> {
    let sdd = sdd::generate_sdd(pdd, cfg);
    let dir = out_dir.join(slugify(&sdd.process_name));
    let mut files = Vec::new();
    let mut emit = |name: &str, content: String| -> Result<()> {
        let p = dir.join(name);
        write_text(&p, &content)?;
        files.push(p);
        Ok(())
    };

    emit("sdd.json", serde_json::to_string_pretty(&sdd)?)?;
    emit("SDD.md", sdd::sdd_markdown(&sdd))?;
    emit(
        "architecture.md",
        mermaid_doc(
            &format!("Architecture: {}", sdd.process_name),
            &architecture::architecture_diagram(&sdd),
        ),
    )?;
    emit(
        "flowchart_process.md",
        mermaid_doc("Process flowchart", &flowcharts::process_flowchart(&sdd)),
    )?;
    emit(
        "flowchart_business_exceptions.md",
        mermaid_doc(
            "Business exception flowchart",
            &flowcharts::business_exception_flowchart(&sdd),
        ),
    )?;
    emit(
        "flowchart_application_exceptions.md",
        mermaid_doc(
            "Application exception flowchart",
            &flowcharts::application_exception_flowchart(&sdd, cfg),
        ),
    )?;
    emit("exception_matrix.md", exception_matrix::exception_matrix_markdown(&sdd))?;
    emit("exception_matrix.csv", exception_matrix::exception_matrix_csv(&sdd))?;
    emit(
        "development_framework.md",
        framework::development_framework_markdown(&sdd, cfg),
    )?;
    emit(
        "templates/cloud_flow_template.json",
        serde_json::to_string_pretty(&templates::cloud_flow_template(&sdd, cfg))?,
    )?;
    if sdd
        .components
        .iter()
        .any(|c| c.kind == crate::models::ComponentKind::PadFlow)
    {
        emit("templates/pad_template.robin", templates::pad_template(&sdd))?;
    }
    Ok(DesignOutput { sdd, files })
}

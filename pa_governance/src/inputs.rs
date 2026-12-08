//! Inputs (Design Documents): PDD reader (.md / .txt / .docx) and SDD loader.
//!
//! PDD layout understood by the parser (Markdown headings, plain `Heading:`
//! lines, or Word paragraphs all work):
//!
//! ```text
//! Process Name: Invoice Processing
//! Description: ...
//! Trigger: Email arrives in the AP mailbox
//! Systems: Outlook, SAP, SharePoint
//! Process Steps:
//!   1. Read the invoice email
//!   2. ...
//! Business Rules:
//!   - Invoices above 10000 need manager approval
//! Business Exceptions:
//!   - Duplicate invoice
//! Application Exceptions:
//!   - SAP login failure
//! ```

use crate::models::{Pdd, Sdd};
use crate::util::{bytes_to_text, read_text_lossy};
use anyhow::{bail, Context, Result};
use regex::Regex;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    None,
    Name,
    Description,
    Trigger,
    Systems,
    Steps,
    Rules,
    BusinessExceptions,
    ApplicationExceptions,
}

pub fn load_pdd(path: &Path) -> Result<Pdd> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let text = match ext.as_str() {
        "docx" => docx_to_text(path)?,
        "md" | "txt" | "markdown" | "" => read_text_lossy(path)?,
        other => bail!("unsupported PDD format '.{other}' (use .md, .txt or .docx)"),
    };
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Process")
        .to_string();
    let pdd = parse_pdd(&text, &fallback_name);
    if pdd.steps.is_empty() {
        bail!(
            "no process steps found in {}. Add a 'Process Steps' section with a numbered or bulleted list.",
            path.display()
        );
    }
    Ok(pdd)
}

pub fn load_sdd(path: &Path) -> Result<Sdd> {
    let text = read_text_lossy(path)?;
    serde_json::from_str(&text).with_context(|| {
        format!(
            "parsing SDD {} (expected the sdd.json produced by `design`)",
            path.display()
        )
    })
}

/// Extract paragraph text from a .docx (word/document.xml).
fn docx_to_text(path: &Path) -> Result<String> {
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .with_context(|| format!("{} is not a valid .docx", path.display()))?;
    let mut xml = Vec::new();
    archive
        .by_name("word/document.xml")
        .context("word/document.xml missing from .docx")?
        .read_to_end(&mut xml)?;
    Ok(docx_xml_to_text(&bytes_to_text(&xml)))
}

pub fn docx_xml_to_text(xml: &str) -> String {
    let para = Regex::new(r"(?s)<w:p[ >].*?</w:p>").unwrap();
    let run_text = Regex::new(r"(?s)<w:t(?: [^>]*)?>(.*?)</w:t>").unwrap();
    let list_marker = Regex::new(r"<w:numPr>").unwrap();
    let mut out = String::new();
    for p in para.find_iter(xml) {
        let p = p.as_str();
        let mut line = String::new();
        for cap in run_text.captures_iter(p) {
            line.push_str(&xml_unescape(&cap[1]));
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if list_marker.is_match(p) && !line.starts_with(['-', '*']) && !starts_numbered(line) {
            out.push_str("- ");
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn starts_numbered(line: &str) -> bool {
    Regex::new(r"^\d+[.)]\s").unwrap().is_match(line)
}

fn heading_section(raw: &str) -> Option<Section> {
    let key: String = raw
        .trim()
        .trim_start_matches('#')
        .trim()
        .trim_end_matches(':')
        .trim()
        .to_lowercase();
    Some(match key.as_str() {
        "process name" | "bot name" | "name" | "project name" | "title" => Section::Name,
        "description" | "overview" | "purpose" | "process description" | "objective" => {
            Section::Description
        }
        "trigger" | "triggers" | "process trigger" | "start condition" => Section::Trigger,
        "systems" | "applications" | "systems and applications" | "systems & applications"
        | "application list" | "integrations" => Section::Systems,
        "process steps" | "steps" | "business steps" | "process flow" | "detailed steps"
        | "as-is steps" | "to-be steps" | "process description steps" => Section::Steps,
        "business rules" | "rules" | "business rule" => Section::Rules,
        "business exceptions" | "business exception" => Section::BusinessExceptions,
        "application exceptions" | "application exception" | "system exceptions"
        | "technical exceptions" => Section::ApplicationExceptions,
        _ => return None,
    })
}

fn strip_bullet(line: &str) -> String {
    let re = Regex::new(r"^\s*(?:[-*\u{2022}]|\d+[.)]|[a-zA-Z][.)])\s+").unwrap();
    re.replace(line, "").trim().to_string()
}

fn split_list(s: &str) -> Vec<String> {
    s.split([',', ';'])
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

pub fn parse_pdd(text: &str, fallback_name: &str) -> Pdd {
    let mut pdd = Pdd::default();
    let mut section = Section::None;
    let mut description: Vec<String> = Vec::new();
    let mut title_candidate: Option<String> = None;

    for raw in text.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // "Heading: inline value" or a bare heading line.
        let (head, inline) = match trimmed.split_once(':') {
            Some((h, rest)) if h.len() <= 40 => (h, rest.trim()),
            _ => (trimmed, ""),
        };
        let is_list_item = Regex::new(r"^\s*(?:[-*\u{2022}]|\d+[.)])\s+")
            .unwrap()
            .is_match(line);
        if !is_list_item {
            if let Some(sec) = heading_section(head) {
                section = sec;
                if !inline.is_empty() {
                    apply(&mut pdd, &mut description, section, inline);
                }
                continue;
            }
        }

        // Unknown Markdown heading: keep as title candidate, reset section.
        if trimmed.starts_with('#') {
            let t = trimmed.trim_start_matches('#').trim().to_string();
            if title_candidate.is_none() && !t.is_empty() {
                title_candidate = Some(t);
            }
            section = Section::None;
            continue;
        }

        apply(&mut pdd, &mut description, section, &strip_bullet(line));
    }

    pdd.description = description.join(" ");
    if pdd.process_name.is_empty() {
        pdd.process_name = title_candidate
            .map(|t| {
                t.trim_start_matches("Process Definition Document")
                    .trim_matches(|c: char| c == '-' || c == ':' || c.is_whitespace())
                    .to_string()
            })
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| fallback_name.to_string());
    }
    pdd
}

fn apply(pdd: &mut Pdd, description: &mut Vec<String>, section: Section, value: &str) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    match section {
        Section::Name => {
            if pdd.process_name.is_empty() {
                pdd.process_name = value.to_string();
            }
        }
        Section::Description => description.push(value.to_string()),
        Section::Trigger => {
            pdd.trigger = Some(match pdd.trigger.take() {
                Some(t) => format!("{t} {value}"),
                None => value.to_string(),
            })
        }
        Section::Systems => pdd.systems.extend(split_list(value)),
        Section::Steps => pdd.steps.push(value.to_string()),
        Section::Rules => pdd.business_rules.push(value.to_string()),
        Section::BusinessExceptions => pdd.business_exceptions.push(value.to_string()),
        Section::ApplicationExceptions => pdd.application_exceptions.push(value.to_string()),
        Section::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Invoice Processing\n\nProcess Name: Invoice Processing\nDescription: Process AP invoices.\nTrigger: Email arrives in the AP mailbox\nSystems: Outlook, SAP; SharePoint\n\n## Process Steps\n1. Read the invoice email\n2. Validate invoice number\n3. Send approval request to the manager\n\n## Business Rules\n- Invoices above 10000 need manager approval\n\n## Business Exceptions\n- Duplicate invoice\n\n## Application Exceptions\n- SAP login failure\n";

    #[test]
    fn parses_all_sections() {
        let p = parse_pdd(SAMPLE, "x");
        assert_eq!(p.process_name, "Invoice Processing");
        assert_eq!(p.steps.len(), 3);
        assert_eq!(p.steps[0], "Read the invoice email");
        assert_eq!(p.systems, vec!["Outlook", "SAP", "SharePoint"]);
        assert_eq!(p.business_rules.len(), 1);
        assert_eq!(p.business_exceptions, vec!["Duplicate invoice"]);
        assert_eq!(p.application_exceptions, vec!["SAP login failure"]);
        assert!(p.trigger.unwrap().contains("AP mailbox"));
    }

    #[test]
    fn falls_back_to_title_then_file_name() {
        let p = parse_pdd("# Payroll Bot\n\nSteps:\n- a step here\n", "file");
        assert_eq!(p.process_name, "Payroll Bot");
        let p = parse_pdd("Steps:\n- a step here\n", "file");
        assert_eq!(p.process_name, "file");
    }

    #[test]
    fn docx_xml_paragraphs() {
        let xml = r#"<w:p><w:r><w:t>Process Steps</w:t></w:r></w:p><w:p><w:pPr><w:numPr></w:numPr></w:pPr><w:r><w:t>Read &amp; check</w:t></w:r></w:p>"#;
        let t = docx_xml_to_text(xml);
        assert!(t.contains("Process Steps\n"));
        assert!(t.contains("- Read & check"));
    }
}

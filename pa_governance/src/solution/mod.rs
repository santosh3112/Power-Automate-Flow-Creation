//! Extract Solution + parse everything into a [`Solution`] the reviewers use.

pub mod cloud;
pub mod extract;
pub mod manifest;
pub mod pad;

use crate::util::normalize_key;
use anyhow::{bail, Result};
use cloud::CloudFlow;
use manifest::{ConnRefDef, EnvVarDef, SolutionManifest, WorkflowMeta};
use pad::PadFlow;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Default)]
pub struct Solution {
    pub manifest: SolutionManifest,
    pub cloud_flows: Vec<CloudFlow>,
    pub pad_flows: Vec<PadFlow>,
    pub env_vars: Vec<EnvVarDef>,
    /// Schema names that have a current value somewhere in the export.
    pub env_var_values: BTreeSet<String>,
    pub conn_refs: Vec<ConnRefDef>,
    /// Plug-in assemblies, PCF controls, web resources, canvas apps, custom connectors.
    pub custom_components: Vec<String>,
    pub supporting_files: Vec<String>,
    pub total_files: usize,
    pub warnings: Vec<String>,
}

impl Solution {
    pub fn display_name(&self) -> String {
        if !self.manifest.display_name.is_empty() {
            self.manifest.display_name.clone()
        } else if !self.manifest.unique_name.is_empty() {
            self.manifest.unique_name.clone()
        } else {
            "Unnamed Solution".into()
        }
    }

    /// Every action across all cloud flows.
    pub fn all_cloud_actions(&self) -> impl Iterator<Item = (&CloudFlow, &cloud::ActionInfo)> {
        self.cloud_flows
            .iter()
            .flat_map(|f| f.actions.iter().map(move |a| (f, a)))
    }

    pub fn is_empty(&self) -> bool {
        self.cloud_flows.is_empty() && self.pad_flows.is_empty()
    }
}

pub fn load_solution(path: &Path) -> Result<Solution> {
    let files = extract::load(path)?;
    parse_files(files)
}

pub fn parse_files(files: extract::SolutionFiles) -> Result<Solution> {
    let mut sol = Solution {
        total_files: files.files.len(),
        warnings: files.warnings.clone(),
        ..Default::default()
    };

    let solution_xml = files.paths_where(|p| p == "solution.xml");
    let custom_xml = files.paths_where(|p| p == "customizations.xml");
    if solution_xml.is_empty() && custom_xml.is_empty() {
        bail!(
            "this does not look like a Power Automate solution: neither solution.xml nor customizations.xml was found"
        );
    }

    if let Some(p) = solution_xml.first() {
        if let Some(m) = files.text(p).and_then(|t| manifest::parse_solution_xml(&t)) {
            sol.manifest = m;
        } else {
            sol.warnings.push("solution.xml could not be parsed".into());
        }
    }

    let mut workflows: Vec<WorkflowMeta> = Vec::new();
    if let Some(p) = custom_xml.first() {
        match files.text(p) {
            Some(t) => {
                if roxmltree::Document::parse(&t).is_err() {
                    sol.warnings.push("customizations.xml is not well-formed XML".into());
                }
                workflows = manifest::parse_workflows(&t);
                sol.env_vars.extend(manifest::parse_env_var_defs(&t));
                sol.env_var_values.extend(manifest::parse_env_var_values(&t));
                sol.conn_refs.extend(manifest::parse_connection_refs(&t));
            }
            None => sol.warnings.push("customizations.xml could not be read".into()),
        }
    }

    // Newer exports split environment variables / connection references into folders.
    for p in files.paths_where(|p| {
        p.contains("environmentvariabledefinitions/") && p.ends_with(".xml")
    }) {
        if let Some(t) = files.text(&p) {
            for d in manifest::parse_env_var_defs(&t) {
                if !sol.env_vars.iter().any(|e| e.schema_name == d.schema_name) {
                    sol.env_vars.push(d);
                }
            }
            sol.env_var_values.extend(manifest::parse_env_var_values(&t));
        }
    }
    for p in files.paths_where(|p| p.ends_with("environmentvariablevalues.json")) {
        if let Some(t) = files.text(&p) {
            collect_env_values_json(&t, &mut sol.env_var_values);
        }
    }
    for p in files.paths_where(|p| p.contains("connectionreferences/") && p.ends_with(".xml")) {
        if let Some(t) = files.text(&p) {
            for c in manifest::parse_connection_refs(&t) {
                if !sol.conn_refs.iter().any(|e| e.logical_name == c.logical_name) {
                    sol.conn_refs.push(c);
                }
            }
        }
    }
    for e in &mut sol.env_vars {
        if sol.env_var_values.contains(&e.schema_name) {
            e.has_value = true;
        }
    }

    // --- cloud flows -----------------------------------------------------
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    let flow_json_paths = files.paths_where(|p| p.starts_with("workflows/") && p.ends_with(".json"));
    for p in &flow_json_paths {
        let meta = workflows.iter().find(|w| {
            !w.json_file.is_empty()
                && normalize_key(w.json_file.trim_start_matches('/'))
                    == normalize_key(p)
        });
        let name = meta
            .map(|m| m.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| flow_name_from_path(p));
        if let Some(text) = files.text(p) {
            if let Some(mut flow) = cloud::parse_cloud_flow(&name, p, &text) {
                flow.activated = meta.and_then(|m| m.activated);
                sol.cloud_flows.push(flow);
                claimed.insert(p.clone());
            }
        }
    }

    // --- PAD flows ---------------------------------------------------------
    for w in workflows.iter().filter(|w| w.category == 6) {
        let Some(cd) = &w.client_data else {
            sol.warnings
                .push(format!("desktop flow '{}' has no embedded definition", w.name));
            continue;
        };
        match pad::extract_script(cd) {
            Some(script) => sol
                .pad_flows
                .push(pad::parse_pad_script(&w.name, "customizations.xml", &script)),
            None => sol.warnings.push(format!(
                "desktop flow '{}': script could not be extracted (flow may be encrypted or in an unsupported format)",
                w.name
            )),
        }
    }
    for p in files.paths_where(|p| {
        (p.ends_with(".robin") || p.ends_with(".pad.txt") || p.ends_with(".txt"))
            && !p.ends_with("readme.txt")
    }) {
        if let Some(text) = files.text(&p) {
            if let Some(script) = pad::extract_script(&text) {
                let name = flow_name_from_path(&p);
                sol.pad_flows.push(pad::parse_pad_script(&name, &p, &script));
                claimed.insert(p);
            }
        }
    }
    // Desktop flow definitions stored as standalone JSON files.
    for p in files.paths_where(|p| p.ends_with(".json") && !p.starts_with("workflows/")) {
        if claimed.contains(&p) {
            continue;
        }
        if let Some(text) = files.text(&p) {
            if text.contains("FUNCTION") && text.contains("END FUNCTION") {
                if let Some(script) = pad::extract_script(&text) {
                    sol.pad_flows
                        .push(pad::parse_pad_script(&flow_name_from_path(&p), &p, &script));
                    claimed.insert(p);
                }
            }
        }
    }

    // --- custom components / supporting files ------------------------------
    for p in files.files.keys() {
        let l = p.to_ascii_lowercase();
        if claimed.contains(p) {
            continue;
        }
        if l.ends_with(".dll")
            || l.starts_with("pluginassemblies/")
            || l.starts_with("controls/")
            || l.starts_with("webresources/")
            || l.starts_with("canvasapps/")
            || l.starts_with("connectors/")
            || l.ends_with(".msapp")
            || l.contains("customconnector")
        {
            sol.custom_components.push(p.clone());
        } else if !matches!(
            l.as_str(),
            "solution.xml" | "customizations.xml" | "[content_types].xml"
        ) {
            sol.supporting_files.push(p.clone());
        }
    }

    sol.cloud_flows.sort_by(|a, b| a.name.cmp(&b.name));
    sol.pad_flows.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(sol)
}

fn flow_name_from_path(p: &str) -> String {
    let file = p.rsplit('/').next().unwrap_or(p);
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
    // Exports append a GUID: "InvoiceMain-1A2B3C4D-....". Trim it.
    let re = regex::Regex::new(r"-[0-9A-Fa-f]{8}(-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}$").unwrap();
    re.replace(stem, "").to_string()
}

fn collect_env_values_json(text: &str, out: &mut BTreeSet<String>) {
    let Ok(v) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return;
    };
    if let Some(m) = v.get("environmentvariabledefinitions").and_then(Value::as_object) {
        for (schema, def) in m {
            let has = def
                .get("environmentvariablevalues")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter().any(|x| {
                        x.get("value")
                            .and_then(Value::as_str)
                            .map(|s| !s.is_empty())
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if has {
                out.insert(schema.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use extract::SolutionFiles;

    pub fn sample_files() -> SolutionFiles {
        let mut f = SolutionFiles::default();
        f.insert(
            "solution.xml",
            br#"<ImportExportXml><SolutionManifest><UniqueName>InvoiceBot</UniqueName><Version>1.0.0.1</Version><Managed>0</Managed></SolutionManifest></ImportExportXml>"#.to_vec(),
        );
        f.insert(
            "customizations.xml",
            br#"<ImportExportXml><Workflows>
              <Workflow WorkflowId="{1}" Name="Invoice Main"><JsonFileName>/Workflows/InvoiceMain-AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE.json</JsonFileName><Category>5</Category><StateCode>1</StateCode></Workflow>
              <Workflow WorkflowId="{2}" Name="SAP Entry"><Category>6</Category><ClientData>FUNCTION Main GLOBAL
    ON BLOCK ERROR
    END
    UIAutomation.Click Element: 'x'
END FUNCTION</ClientData></Workflow></Workflows></ImportExportXml>"#
                .to_vec(),
        );
        f.insert(
            "Workflows/InvoiceMain-AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE.json",
            br#"{"properties":{"definition":{"triggers":{"T":{"type":"Request"}},"actions":{"A":{"type":"Compose","runAfter":{},"inputs":"x"}}}}}"#.to_vec(),
        );
        f
    }

    #[test]
    fn loads_cloud_and_pad() {
        let s = parse_files(sample_files()).unwrap();
        assert_eq!(s.manifest.unique_name, "InvoiceBot");
        assert_eq!(s.cloud_flows.len(), 1);
        assert_eq!(s.cloud_flows[0].name, "Invoice Main");
        assert_eq!(s.pad_flows.len(), 1);
        assert_eq!(s.pad_flows[0].name, "SAP Entry");
    }

    #[test]
    fn rejects_non_solution() {
        let mut f = SolutionFiles::default();
        f.insert("readme.md", b"hi".to_vec());
        assert!(parse_files(f).is_err());
    }

    #[test]
    fn guid_suffix_is_trimmed() {
        assert_eq!(
            flow_name_from_path("Workflows/Main-1A2B3C4D-1111-2222-3333-444455556666.json"),
            "Main"
        );
    }
}

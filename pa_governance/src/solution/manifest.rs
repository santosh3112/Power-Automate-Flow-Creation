//! Parse `solution.xml` and `customizations.xml` (and the split-out
//! environment variable / connection reference files used by newer exports).

use roxmltree::{Document, Node};

#[derive(Debug, Default, Clone)]
pub struct SolutionManifest {
    pub unique_name: String,
    pub display_name: String,
    pub version: String,
    pub managed: Option<bool>,
    pub publisher_prefix: String,
}

#[derive(Debug, Clone)]
pub struct WorkflowMeta {
    pub id: String,
    pub name: String,
    pub json_file: String,
    /// 5 = cloud flow, 6 = desktop flow, others = classic workflow / action / BPF.
    pub category: i32,
    pub activated: Option<bool>,
    pub description: String,
    /// Raw `ClientData` payload (desktop flows keep their definition here).
    pub client_data: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvVarType {
    String,
    Number,
    Json,
    Boolean,
    DataSource,
    Secret,
    Unknown,
}

impl EnvVarType {
    pub fn from_code(code: &str) -> EnvVarType {
        match code.trim() {
            "100000000" => EnvVarType::String,
            "100000001" => EnvVarType::Number,
            "100000002" => EnvVarType::Json,
            "100000003" => EnvVarType::Boolean,
            "100000004" => EnvVarType::DataSource,
            "100000005" => EnvVarType::Secret,
            _ => EnvVarType::Unknown,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            EnvVarType::String => "Text",
            EnvVarType::Number => "Number",
            EnvVarType::Json => "JSON",
            EnvVarType::Boolean => "Yes/No",
            EnvVarType::DataSource => "Data source",
            EnvVarType::Secret => "Secret",
            EnvVarType::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone)]
pub struct EnvVarDef {
    pub schema_name: String,
    pub display_name: String,
    pub var_type: EnvVarType,
    pub has_default: bool,
    pub has_value: bool,
}

#[derive(Debug, Clone)]
pub struct ConnRefDef {
    pub logical_name: String,
    pub display_name: String,
    /// Last segment of the connector id, e.g. `shared_office365`.
    pub connector: String,
}

fn tag_is(node: &Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name().eq_ignore_ascii_case(name)
}

fn attr_ci(node: &Node, name: &str) -> Option<String> {
    node.attributes()
        .find(|a| a.name().eq_ignore_ascii_case(name))
        .map(|a| a.value().to_string())
}

fn child_text(node: &Node, name: &str) -> Option<String> {
    node.children()
        .find(|c| tag_is(c, name))
        .map(|c| {
            c.text()
                .map(str::to_string)
                .unwrap_or_else(|| c.descendants().filter_map(|d| d.text()).collect::<String>())
        })
        .map(|s| s.trim().to_string())
}

fn last_segment(s: &str) -> String {
    s.trim_end_matches('/').rsplit('/').next().unwrap_or(s).to_string()
}

pub fn parse_solution_xml(xml: &str) -> Option<SolutionManifest> {
    let doc = Document::parse(xml).ok()?;
    let manifest = doc
        .descendants()
        .find(|n| tag_is(n, "SolutionManifest"))?;
    let mut m = SolutionManifest {
        unique_name: child_text(&manifest, "UniqueName").unwrap_or_default(),
        version: child_text(&manifest, "Version").unwrap_or_default(),
        ..Default::default()
    };
    m.managed = child_text(&manifest, "Managed").map(|v| v.trim() == "1");
    m.display_name = manifest
        .children()
        .find(|c| tag_is(c, "LocalizedNames"))
        .and_then(|ln| {
            ln.children()
                .find(|c| tag_is(c, "LocalizedName"))
                .and_then(|c| attr_ci(&c, "description"))
        })
        .unwrap_or_else(|| m.unique_name.clone());
    m.publisher_prefix = manifest
        .descendants()
        .find(|n| tag_is(n, "CustomizationPrefix"))
        .and_then(|n| n.text())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    Some(m)
}

pub fn parse_workflows(xml: &str) -> Vec<WorkflowMeta> {
    let Ok(doc) = Document::parse(xml) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| tag_is(n, "Workflow") && attr_ci(n, "WorkflowId").is_some())
        .map(|n| WorkflowMeta {
            id: attr_ci(&n, "WorkflowId").unwrap_or_default(),
            name: attr_ci(&n, "Name")
                .or_else(|| child_text(&n, "Name"))
                .unwrap_or_default(),
            json_file: child_text(&n, "JsonFileName").unwrap_or_default(),
            category: child_text(&n, "Category")
                .and_then(|c| c.parse().ok())
                .unwrap_or(-1),
            activated: child_text(&n, "StateCode").map(|s| s.trim() == "1"),
            description: child_text(&n, "Description").unwrap_or_default(),
            client_data: child_text(&n, "ClientData").filter(|s| !s.is_empty()),
        })
        .collect()
}

pub fn parse_env_var_defs(xml: &str) -> Vec<EnvVarDef> {
    let Ok(doc) = Document::parse(xml) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| tag_is(n, "environmentvariabledefinition"))
        .filter_map(|n| {
            let schema = attr_ci(&n, "schemaname").or_else(|| child_text(&n, "schemaname"))?;
            let display = n
                .children()
                .find(|c| tag_is(c, "displayname"))
                .and_then(|d| {
                    d.children()
                        .find(|c| tag_is(c, "label"))
                        .and_then(|l| attr_ci(&l, "description"))
                        .or_else(|| d.text().map(|t| t.trim().to_string()))
                })
                .unwrap_or_else(|| schema.clone());
            let has_value = n.descendants().any(|d| tag_is(&d, "environmentvariablevalue"))
                && n.descendants()
                    .filter(|d| tag_is(d, "value"))
                    .any(|d| d.text().map(|t| !t.trim().is_empty()).unwrap_or(false));
            Some(EnvVarDef {
                schema_name: schema,
                display_name: display,
                var_type: EnvVarType::from_code(&child_text(&n, "type").unwrap_or_default()),
                has_default: child_text(&n, "defaultvalue")
                    .map(|v| !v.is_empty())
                    .unwrap_or(false),
                has_value,
            })
        })
        .collect()
}

/// Schema names that have a value in an `environmentvariablevalue` document.
pub fn parse_env_var_values(xml: &str) -> Vec<String> {
    let Ok(doc) = Document::parse(xml) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| tag_is(n, "environmentvariablevalue"))
        .filter(|n| {
            child_text(n, "value")
                .map(|v| !v.is_empty())
                .unwrap_or(false)
        })
        .filter_map(|n| attr_ci(&n, "schemaname").or_else(|| child_text(&n, "schemaname")))
        .collect()
}

pub fn parse_connection_refs(xml: &str) -> Vec<ConnRefDef> {
    let Ok(doc) = Document::parse(xml) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| tag_is(n, "connectionreference"))
        .filter_map(|n| {
            let logical = attr_ci(&n, "connectionreferencelogicalname")
                .or_else(|| child_text(&n, "connectionreferencelogicalname"))?;
            let connector = child_text(&n, "connectorid")
                .map(|c| last_segment(&c))
                .unwrap_or_default();
            Some(ConnRefDef {
                display_name: child_text(&n, "connectionreferencedisplayname")
                    .unwrap_or_else(|| logical.clone()),
                logical_name: logical,
                connector,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solution_manifest() {
        let xml = r#"<ImportExportXml><SolutionManifest><UniqueName>InvoiceBot</UniqueName>
        <LocalizedNames><LocalizedName description="Invoice Bot" languagecode="1033"/></LocalizedNames>
        <Version>1.0.0.3</Version><Managed>1</Managed>
        <Publisher><UniqueName>contoso</UniqueName><CustomizationPrefix>ctso</CustomizationPrefix></Publisher>
        </SolutionManifest></ImportExportXml>"#;
        let m = parse_solution_xml(xml).unwrap();
        assert_eq!(m.unique_name, "InvoiceBot");
        assert_eq!(m.display_name, "Invoice Bot");
        assert_eq!(m.managed, Some(true));
        assert_eq!(m.publisher_prefix, "ctso");
    }

    #[test]
    fn workflows_env_and_connections() {
        let xml = r#"<ImportExportXml><Workflows>
          <Workflow WorkflowId="{1}" Name="Main"><JsonFileName>/Workflows/Main-1.json</JsonFileName><Category>5</Category><StateCode>1</StateCode></Workflow>
          <Workflow WorkflowId="{2}" Name="Desk"><Category>6</Category><ClientData>{"a":1}</ClientData></Workflow></Workflows>
          <EnvironmentVariableDefinitions><EnvironmentVariableDefinition schemaname="ctso_Mailbox"><type>100000000</type><defaultvalue>ap@x.com</defaultvalue></EnvironmentVariableDefinition></EnvironmentVariableDefinitions>
          <connectionreferences><connectionreference connectionreferencelogicalname="ctso_o365"><connectorid>/providers/Microsoft.PowerApps/apis/shared_office365</connectorid></connectionreference></connectionreferences>
        </ImportExportXml>"#;
        let w = parse_workflows(xml);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].category, 5);
        assert_eq!(w[0].activated, Some(true));
        assert_eq!(w[1].client_data.as_deref(), Some("{\"a\":1}"));
        let e = parse_env_var_defs(xml);
        assert_eq!(e[0].var_type, EnvVarType::String);
        assert!(e[0].has_default);
        let c = parse_connection_refs(xml);
        assert_eq!(c[0].connector, "shared_office365");
    }
}

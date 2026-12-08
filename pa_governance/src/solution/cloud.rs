//! Cloud flow definition parser (`properties.definition` JSON).
//!
//! Flattens nested scopes / conditions / loops / switch cases into a single
//! action list, preserving the parent chain and `runAfter` configuration so
//! reviewers can recognise Try / Catch / Finally structures.

use regex::Regex;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default)]
pub struct TriggerInfo {
    pub name: String,
    pub kind: String,
    pub operation_id: String,
    pub api: String,
}

#[derive(Debug, Clone, Default)]
pub struct ActionInfo {
    pub name: String,
    /// Workflow Definition Language action type (Scope, If, Http, OpenApiConnection...).
    pub kind: String,
    /// Names of containing actions, outermost first.
    pub path: Vec<String>,
    /// Identifier of the sibling group this action belongs to
    /// (`""` for the flow's top level).
    pub group: String,
    pub run_after: Vec<(String, Vec<String>)>,
    pub operation_id: String,
    pub api: String,
    pub has_retry: bool,
    pub retry_disabled: bool,
    pub secure_data: bool,
    pub inputs_text: String,
    pub expression_text: String,
    pub terminate_status: Option<String>,
    pub literal_secrets: Vec<String>,
    pub hardcoded_urls: Vec<String>,
    pub hardcoded_emails: Vec<String>,
    pub direct_children: Vec<String>,
    /// `metadata.description` / `description` of the action.
    pub description: String,
    /// Still contains a template `TODO` placeholder.
    pub is_stub: bool,

}

impl ActionInfo {
    pub fn is_container(&self) -> bool {
        matches!(
            self.kind.to_ascii_lowercase().as_str(),
            "scope" | "if" | "foreach" | "until" | "switch"
        )
    }

    pub fn is_scope(&self) -> bool {
        self.kind.eq_ignore_ascii_case("scope")
    }

    pub fn is_loop(&self) -> bool {
        matches!(self.kind.to_ascii_lowercase().as_str(), "foreach" | "until")
    }

    pub fn is_http(&self) -> bool {
        self.kind.eq_ignore_ascii_case("http")
    }

    /// Calls an external service (HTTP or a connector operation).
    pub fn is_external_call(&self) -> bool {
        let k = self.kind.to_ascii_lowercase();
        k == "http"
            || k == "httpwebhook"
            || k == "apiconnection"
            || k == "apiconnectionwebhook"
            || k == "openapiconnection"
            || k == "openapiconnectionwebhook"
    }

    pub fn is_child_flow(&self) -> bool {
        self.kind.eq_ignore_ascii_case("workflow")
    }

    pub fn top_level_parent(&self) -> Option<&String> {
        self.path.first()
    }

    /// Statuses that trigger this action when any of its predecessors ends so.
    pub fn run_after_statuses(&self) -> BTreeSet<String> {
        self.run_after
            .iter()
            .flat_map(|(_, s)| s.iter().map(|x| x.to_ascii_lowercase()))
            .collect()
    }

    /// Lower-cased text used for operation classification.
    pub fn op_text(&self) -> String {
        format!("{} {} {}", self.operation_id, self.api, self.name).to_ascii_lowercase()
    }
}

#[derive(Debug, Clone, Default)]
pub struct CloudFlow {
    pub name: String,
    pub file: String,
    pub activated: Option<bool>,
    pub trigger: Option<TriggerInfo>,
    pub actions: Vec<ActionInfo>,
    /// Environment variable schema names referenced by the definition.
    pub env_vars_used: BTreeSet<String>,
    /// `connectionReferences` keys -> logical name when set.
    pub connection_refs: Vec<(String, Option<String>)>,
    pub parse_error: Option<String>,
}

impl CloudFlow {
    pub fn top_level(&self) -> impl Iterator<Item = &ActionInfo> {
        self.actions.iter().filter(|a| a.path.is_empty())
    }

    pub fn action(&self, name: &str) -> Option<&ActionInfo> {
        self.actions.iter().find(|a| a.name == name)
    }
}

const SECRET_KEYS: &[&str] = &[
    "password", "passwd", "secret", "apikey", "api_key", "clientsecret", "client_secret",
    "accesstoken", "access_token", "authorization", "ocp-apim-subscription-key", "sas",
];

fn child_free_text(v: &Value) -> String {
    let mut clone = v.clone();
    if let Value::Object(m) = &mut clone {
        for k in ["actions", "else", "cases", "default"] {
            m.remove(k);
        }
    }
    serde_json::to_string(&clone).unwrap_or_default()
}

fn find_key<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => {
            if let Some(found) = m.get(key) {
                return Some(found);
            }
            m.values().find_map(|c| find_key(c, key))
        }
        Value::Array(a) => a.iter().find_map(|c| find_key(c, key)),
        _ => None,
    }
}

/// Collect `key path` of string leaves whose key looks like a secret and whose
/// value is a literal rather than an expression.
fn literal_secrets(v: &Value, path: &str, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, val) in m {
                let key_l = k.to_ascii_lowercase();
                let p = format!("{path}/{k}");
                if let Value::String(s) = val {
                    let is_secret_key = SECRET_KEYS.iter().any(|sk| key_l == *sk || key_l.contains(sk));
                    if is_secret_key
                        && !s.trim().is_empty()
                        && !s.trim_start().starts_with('@')
                        && !s.contains("@{")
                    {
                        out.push(p);
                    }
                } else {
                    literal_secrets(val, &p, out);
                }
            }
        }
        Value::Array(a) => {
            for (i, c) in a.iter().enumerate() {
                literal_secrets(c, &format!("{path}[{i}]"), out);
            }
        }
        _ => {}
    }
}

fn literal_strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Object(m) => m.values().for_each(|c| literal_strings(c, out)),
        Value::Array(a) => a.iter().for_each(|c| literal_strings(c, out)),
        _ => {}
    }
}

fn parse_run_after(v: &Value) -> Vec<(String, Vec<String>)> {
    v.get("runAfter")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| {
                    let statuses = v
                        .as_array()
                        .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
                        .unwrap_or_default();
                    (k.clone(), statuses)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn host_info(inputs: Option<&Value>) -> (String, String) {
    let host = inputs.and_then(|i| i.get("host"));
    let op = host
        .and_then(|h| h.get("operationId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let api = host
        .and_then(|h| {
            h.get("connectionName")
                .and_then(Value::as_str)
                .or_else(|| h.get("apiId").and_then(Value::as_str))
        })
        .map(|s| s.rsplit('/').next().unwrap_or(s).to_string())
        .unwrap_or_default();
    (op, api)
}

fn walk_actions(
    actions: &Map<String, Value>,
    path: &[String],
    group: &str,
    out: &mut Vec<ActionInfo>,
) {
    let url_re = Regex::new(r#"(?i)^https?://[^\s@]+$"#).unwrap();
    let email_re = Regex::new(r"^[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}$").unwrap();

    for (name, val) in actions {
        let kind = val.get("type").and_then(Value::as_str).unwrap_or("").to_string();
        let inputs = val.get("inputs");
        let (operation_id, api) = host_info(inputs);

        let mut info = ActionInfo {
            name: name.clone(),
            kind: kind.clone(),
            path: path.to_vec(),
            group: group.to_string(),
            run_after: parse_run_after(val),
            operation_id,
            api,
            inputs_text: child_free_text(val),
            ..Default::default()
        };
        info.description = val
            .get("metadata")
            .and_then(|m| m.get("description"))
            .or_else(|| val.get("description"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        info.is_stub = info.inputs_text.contains("TODO");



        // Retry policy may sit on inputs or on the action itself.
        let own = {
            let mut c = val.clone();
            if let Value::Object(m) = &mut c {
                for k in ["actions", "else", "cases", "default"] {
                    m.remove(k);
                }
            }
            c
        };
        if let Some(rp) = find_key(&own, "retryPolicy") {
            let t = rp.get("type").and_then(Value::as_str).unwrap_or("");
            info.retry_disabled = t.eq_ignore_ascii_case("none");
            info.has_retry = !info.retry_disabled;
        }
        if let Some(sd) = find_key(&own, "secureData") {
            info.secure_data = sd
                .get("properties")
                .and_then(Value::as_array)
                .map(|a| !a.is_empty())
                .unwrap_or(false);
        }
        if kind.eq_ignore_ascii_case("terminate") {
            info.terminate_status = inputs
                .and_then(|i| i.get("runStatus"))
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if let Some(i) = inputs {
            literal_secrets(i, "inputs", &mut info.literal_secrets);
            let mut strings = Vec::new();
            literal_strings(i, &mut strings);
            for s in strings {
                let s = s.trim();
                if url_re.is_match(s) {
                    info.hardcoded_urls.push(s.to_string());
                }
                for part in s.split([';', ',']) {
                    if email_re.is_match(part.trim()) {
                        info.hardcoded_emails.push(part.trim().to_string());
                    }
                }
            }
        }
        info.expression_text = ["expression", "foreach"]
            .iter()
            .filter_map(|k| val.get(*k))
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join(" ");

        let mut child_path = path.to_vec();
        child_path.push(name.clone());

        let mut nested: Vec<(String, &Map<String, Value>)> = Vec::new();
        if let Some(m) = val.get("actions").and_then(Value::as_object) {
            nested.push((format!("{name}"), m));
        }
        if let Some(m) = val
            .get("else")
            .and_then(|e| e.get("actions"))
            .and_then(Value::as_object)
        {
            nested.push((format!("{name}#else"), m));
        }
        if let Some(cases) = val.get("cases").and_then(Value::as_object) {
            for (case_name, case) in cases {
                if let Some(m) = case.get("actions").and_then(Value::as_object) {
                    nested.push((format!("{name}#case:{case_name}"), m));
                }
            }
        }
        if let Some(m) = val
            .get("default")
            .and_then(|d| d.get("actions"))
            .and_then(Value::as_object)
        {
            nested.push((format!("{name}#default"), m));
        }
        for (_, m) in &nested {
            info.direct_children.extend(m.keys().cloned());
        }
        out.push(info);
        for (g, m) in nested {
            walk_actions(m, &child_path, &g, out);
        }
    }
}

pub fn parse_cloud_flow(name: &str, file: &str, json_text: &str) -> Option<CloudFlow> {
    let root: Value = match serde_json::from_str(json_text.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(e) => {
            return Some(CloudFlow {
                name: name.into(),
                file: file.into(),
                parse_error: Some(format!("invalid JSON: {e}")),
                ..Default::default()
            })
        }
    };
    let props = root.get("properties")?;
    let def = props.get("definition")?;
    let mut flow = CloudFlow {
        name: name.into(),
        file: file.into(),
        ..Default::default()
    };

    if let Some(trigs) = def.get("triggers").and_then(Value::as_object) {
        if let Some((tn, tv)) = trigs.iter().next() {
            let (operation_id, api) = host_info(tv.get("inputs"));
            flow.trigger = Some(TriggerInfo {
                name: tn.clone(),
                kind: tv.get("type").and_then(Value::as_str).unwrap_or("").into(),
                operation_id,
                api,
            });
        }
    }
    if let Some(acts) = def.get("actions").and_then(Value::as_object) {
        walk_actions(acts, &[], "", &mut flow.actions);
    }
    if let Some(refs) = props.get("connectionReferences").and_then(Value::as_object) {
        for (k, v) in refs {
            let logical = v
                .get("connection")
                .and_then(|c| c.get("connectionReferenceLogicalName"))
                .and_then(Value::as_str)
                .map(str::to_string);
            flow.connection_refs.push((k.clone(), logical));
        }
    }

    // Environment variables appear as definition parameters.
    let mut declared: Vec<(String, String)> = Vec::new();
    if let Some(params) = def.get("parameters").and_then(Value::as_object) {
        for (pname, pv) in params {
            if pname.starts_with('$') {
                continue;
            }
            let schema = pv
                .get("metadata")
                .and_then(|m| m.get("schemaName"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    let open = pname.rfind('(')?;
                    pname.ends_with(')').then(|| pname[open + 1..pname.len() - 1].to_string())
                })
                .unwrap_or_else(|| pname.clone());
            declared.push((pname.clone(), schema));
        }
    }
    let def_text = def.to_string();
    let used_re = Regex::new(r"parameters\(\\?'([^']+?)\\?'\)").unwrap();
    for cap in used_re.captures_iter(&def_text) {
        let pname = &cap[1];
        if pname.starts_with('$') {
            continue;
        }
        let schema = declared
            .iter()
            .find(|(p, _)| p == pname)
            .map(|(_, s)| s.clone())
            .unwrap_or_else(|| pname.to_string());
        flow.env_vars_used.insert(schema);
    }
    Some(flow)
}

/// Sample cloud flow used by tests across modules.
#[cfg(test)]
pub fn tests_sample() -> &'static str {
    tests::SAMPLE
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const SAMPLE: &str = r#"{
      "properties": {
        "connectionReferences": {"shared_office365": {"connection": {"connectionReferenceLogicalName": "ctso_o365"}}},
        "definition": {
          "parameters": {"Mailbox (ctso_Mailbox)": {"type":"String","metadata":{"schemaName":"ctso_Mailbox"}}, "$connections": {"type":"Object"}},
          "triggers": {"When_a_new_email_arrives": {"type":"OpenApiConnection","inputs":{"host":{"connectionName":"shared_office365","operationId":"OnNewEmailV3"}}}},
          "actions": {
            "Try": {"type":"Scope","runAfter":{},"actions":{
               "Get_invoice": {"type":"Http","runAfter":{},"inputs":{"method":"GET","uri":"https://api.example.com/inv","retryPolicy":{"type":"fixed","count":3,"interval":"PT10S"},"headers":{"Authorization":"Bearer abc"}}},
               "Check": {"type":"If","runAfter":{"Get_invoice":["Succeeded"]},"expression":{"greater":["@triggerBody()?['amount']",10000]},"actions":{"Notify":{"type":"OpenApiConnection","runAfter":{},"inputs":{"host":{"connectionName":"shared_office365","operationId":"SendEmailV2"},"parameters":{"emailMessage/To":"@parameters('Mailbox (ctso_Mailbox)')"}}}},"else":{"actions":{}}}
            }},
            "Catch": {"type":"Scope","runAfter":{"Try":["Failed","TimedOut"]},"actions":{}},
            "Finally": {"type":"Scope","runAfter":{"Try":["Succeeded"],"Catch":["Succeeded","Failed","Skipped","TimedOut"]},"actions":{}}
          }
        }
      }
    }"#;

    #[test]
    fn flattens_and_detects_structure() {
        let f = parse_cloud_flow("Main", "Workflows/Main.json", SAMPLE).unwrap();
        assert_eq!(f.trigger.as_ref().unwrap().operation_id, "OnNewEmailV3");
        assert!(f.action("Notify").unwrap().path == vec!["Try".to_string(), "Check".to_string()]);
        assert_eq!(f.top_level().count(), 3);
        let get = f.action("Get_invoice").unwrap();
        assert!(get.has_retry);
        assert!(!get.literal_secrets.is_empty());
        assert_eq!(get.hardcoded_urls.len(), 1);
        assert!(f.env_vars_used.contains("ctso_Mailbox"));
        assert_eq!(f.connection_refs[0].1.as_deref(), Some("ctso_o365"));
        assert!(f.action("Catch").unwrap().run_after_statuses().contains("failed"));
    }

    #[test]
    fn non_flow_json_is_ignored() {
        assert!(parse_cloud_flow("x", "x.json", r#"{"foo":1}"#).is_none());
    }
}

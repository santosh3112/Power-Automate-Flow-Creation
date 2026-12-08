//! Power Automate for desktop (PAD) flow parser.
//!
//! A PAD flow is a "Robin" script. Inside a solution it is carried in the
//! workflow row's `ClientData` (category 6); standalone `.robin` / `.txt`
//! exports are also accepted. The parser is line based and deliberately
//! tolerant: it extracts subflows, actions, error-handling blocks, control
//! flow, and literal secrets.

use regex::Regex;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default)]
pub struct PadSubflow {
    pub name: String,
    pub is_main: bool,
    pub actions: Vec<String>,
    pub has_block_error: bool,
    pub has_action_error: bool,
    pub has_log_action: bool,
    pub has_retry: bool,
    pub calls: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PadFlow {
    pub name: String,
    pub file: String,
    pub subflows: Vec<PadSubflow>,
    /// Every action line, e.g. `Excel.ReadFromExcel`.
    pub actions: Vec<String>,
    pub ui_actions: usize,
    pub app_actions: usize,
    pub data_actions: usize,
    pub control_blocks: usize,
    pub calls_other_flow: usize,
    pub literal_secrets: Vec<String>,
    pub uses_sensitive_variables: bool,
    /// The script mentions passwords / credentials / tokens anywhere.
    pub mentions_credentials: bool,
    /// Lines still carrying a template `TODO` marker.
    pub todo_markers: usize,
    pub input_variables: Vec<String>,
    pub script_lines: usize,
    pub parse_note: Option<String>,
}

impl PadFlow {
    pub fn total_actions(&self) -> usize {
        self.actions.len()
    }

    pub fn subflow_names(&self) -> BTreeSet<String> {
        self.subflows.iter().map(|s| s.name.clone()).collect()
    }

    pub fn non_main_subflows(&self) -> usize {
        self.subflows.iter().filter(|s| !s.is_main).count()
    }
}

/// Pull Robin script text out of a `ClientData` blob or a raw file.
pub fn extract_script(raw: &str) -> Option<String> {
    let raw = raw.trim_start_matches('\u{feff}').trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with('{') || raw.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<Value>(raw) {
            let mut best: Option<String> = None;
            find_script(&v, &mut best);
            return best;
        }
    }
    looks_like_robin(raw).then(|| raw.to_string())
}

fn looks_like_robin(s: &str) -> bool {
    let re = Regex::new(r"(?m)^\s*(FUNCTION\s+\w+|SET\s+\S+\s+TO|ON BLOCK ERROR|@@|[A-Z][A-Za-z]+\.[A-Z][A-Za-z]+)")
        .unwrap();
    re.is_match(s)
}

fn find_script(v: &Value, best: &mut Option<String>) {
    match v {
        Value::String(s) => {
            // Nested JSON string (ClientData is frequently double-encoded).
            let t = s.trim();
            if (t.starts_with('{') || t.starts_with('[')) && t.len() > 2 {
                if let Ok(inner) = serde_json::from_str::<Value>(t) {
                    find_script(&inner, best);
                    return;
                }
            }
            if s.contains('\n') && looks_like_robin(s) && best.as_ref().map(|b| s.len() > b.len()).unwrap_or(true) {
                *best = Some(s.clone());
            }
        }
        Value::Object(m) => m.values().for_each(|c| find_script(c, best)),
        Value::Array(a) => a.iter().for_each(|c| find_script(c, best)),
        _ => {}
    }
}

const SECRET_WORDS: &[&str] = &["password", "passwd", "pwd", "secret", "apikey", "api_key", "token"];

pub fn parse_pad_script(name: &str, file: &str, script: &str) -> PadFlow {
    let func_re = Regex::new(r"^FUNCTION\s+(\w+)(?:\s+(GLOBAL))?").unwrap();
    let action_re = Regex::new(r"^([A-Z][A-Za-z0-9]*)\.([A-Z][A-Za-z0-9]*)\b").unwrap();
    let run_re = Regex::new(r"^RUN\s+(\w+)").unwrap();
    let set_re = Regex::new(r#"^SET\s+(\S+)\s+TO\s+(.*)$"#).unwrap();
    let ctrl_re = Regex::new(r"^(IF|IF NOT|LOOP|FOR EACH|SWITCH|WAIT)\b").unwrap();
    let retry_re = Regex::new(r"(?i)\bretry|attempts?|try\s*count").unwrap();

    let mut flow = PadFlow {
        name: name.into(),
        file: file.into(),
        script_lines: script.lines().count(),
        ..Default::default()
    };
    let mut current: Option<PadSubflow> = None;
    let mut implicit = PadSubflow {
        name: "Main".into(),
        is_main: true,
        ..Default::default()
    };
    let mut saw_function = false;

    for raw in script.lines() {
        let line = raw.trim();
        if line.contains("TODO") {
            flow.todo_markers += 1;
        }
        if line.is_empty() || line.starts_with("#") && !line.starts_with("#@") {
            continue;
        }
        if line.starts_with("@@") {
            // Metadata comments (e.g. @@copilotGeneratedAction).
            if line.to_ascii_lowercase().contains("sensitive") {
                flow.uses_sensitive_variables = true;
            }
            continue;
        }
        let upper = line.to_ascii_uppercase();
        let lower_line = line.to_ascii_lowercase();
        if SECRET_WORDS.iter().any(|w| lower_line.contains(w)) || lower_line.contains("credential") {
            flow.mentions_credentials = true;
        }

        if let Some(c) = func_re.captures(line) {
            saw_function = true;
            if let Some(done) = current.take() {
                flow.subflows.push(done);
            }
            let fname = c[1].to_string();
            current = Some(PadSubflow {
                is_main: fname.eq_ignore_ascii_case("main"),
                name: fname,
                ..Default::default()
            });
            continue;
        }
        if upper.starts_with("END FUNCTION") {
            if let Some(done) = current.take() {
                flow.subflows.push(done);
            }
            continue;
        }

        let sf = current.as_mut().unwrap_or(&mut implicit);

        if upper.starts_with("ON BLOCK ERROR") {
            sf.has_block_error = true;
            continue;
        }
        if upper == "ON ERROR" || upper.starts_with("ON ERROR ") {
            sf.has_action_error = true;
            continue;
        }
        if retry_re.is_match(line) && (upper.starts_with("ON ") || line.contains("Retry") || line.contains("retry")) {
            sf.has_retry = true;
        }
        if let Some(c) = run_re.captures(line) {
            sf.calls.push(c[1].to_string());
            continue;
        }
        if let Some(c) = set_re.captures(line) {
            let var = c[1].to_ascii_lowercase();
            let value = c[2].trim();
            if SECRET_WORDS.iter().any(|w| var.contains(w))
                && (value.starts_with('\'') || value.starts_with('"'))
                && value.len() > 2
                && !value.contains('%')
            {
                flow.literal_secrets.push(format!("{} in {}", c[1].trim(), sf.name));
            }
            continue;
        }
        if ctrl_re.is_match(&upper) {
            flow.control_blocks += 1;
            continue;
        }
        if matches!(upper.as_str(), "END" | "ELSE" | "CASE" | "DEFAULT" | "NEXT LOOP" | "EXIT LOOP" | "END IF") {
            continue;
        }

        if let Some(c) = action_re.captures(line) {
            let ns = c[1].to_string();
            let act = c[2].to_string();
            let full = format!("{ns}.{act}");
            sf.actions.push(full.clone());
            flow.actions.push(full.clone());

            let ns_l = ns.to_ascii_lowercase();
            let act_l = act.to_ascii_lowercase();
            if matches!(
                ns_l.as_str(),
                "uiautomation" | "webautomation" | "mouseandkeyboard" | "display" | "ocr" | "terminalemulation"
            ) {
                flow.ui_actions += 1;
            }
            if matches!(
                ns_l.as_str(),
                "system" | "excel" | "outlook" | "browser" | "webautomation" | "uiautomation" | "word" | "terminalemulation"
            ) {
                flow.app_actions += 1;
            }
            if matches!(
                ns_l.as_str(),
                "text" | "variables" | "datetime" | "conversion" | "list" | "datatable" | "file" | "folder" | "xml" | "json" | "database" | "scripting" | "excel" | "cryptography" | "csv"
            ) {
                flow.data_actions += 1;
            }
            if ns_l.contains("log") || act_l.contains("log") || act_l.contains("writetext") && line.to_ascii_lowercase().contains("log") {
                sf.has_log_action = true;
            }
            if act_l.contains("runflow") || act_l.contains("runcloudflow") || act_l.contains("runpowerautomate") {
                flow.calls_other_flow += 1;
            }
            if ns_l == "variables" && act_l.contains("sensitive") {
                flow.uses_sensitive_variables = true;
            }
            if line.contains("IsSensitive") || line.contains("Sensitive: True") || line.contains("Sensitive=True") {
                flow.uses_sensitive_variables = true;
            }
            if retry_re.is_match(line) {
                sf.has_retry = true;
            }
            if SECRET_WORDS.iter().any(|w| line.to_ascii_lowercase().contains(w))
                && Regex::new(r#"(?i)(password|secret|apikey|token)\s*:\s*(['"])[^'"%]{3,}\2"#)
                    .unwrap()
                    .is_match(line)
            {
                flow.literal_secrets.push(format!("{full} in {}", sf.name));
            }
        }
    }
    if let Some(done) = current.take() {
        flow.subflows.push(done);
    }
    if !saw_function {
        flow.subflows.push(implicit);
        flow.parse_note = Some("no FUNCTION blocks found; treated as a single Main flow".into());
    } else if !implicit.actions.is_empty() {
        flow.subflows.push(implicit);
    }
    if flow.subflows.iter().all(|s| !s.is_main) {
        // Newer PAD scripts name the entry function "Main"; keep reviewer logic
        // simple by marking the first one when none is named so.
        if let Some(first) = flow.subflows.first_mut() {
            first.is_main = true;
        }
    }
    flow
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const SCRIPT: &str = "FUNCTION Main GLOBAL\n    ON BLOCK ERROR\n        System.RunApplication.RunApplication Path: 'sap.exe'\n    END\n    SET Password TO 'hunter2'\n    RUN LoginToSap\n    IF x = 1 THEN\n        Excel.ReadFromExcel File: 'a.xlsx'\n    END\nEND FUNCTION\nFUNCTION LoginToSap GLOBAL\n    UIAutomation.Click Element: 'btn'\n    ON ERROR\n    END\nEND FUNCTION\n";

    #[test]
    fn parses_subflows_and_blocks() {
        let f = parse_pad_script("Bot", "x", SCRIPT);
        assert_eq!(f.subflows.len(), 2);
        let main = f.subflows.iter().find(|s| s.is_main).unwrap();
        assert!(main.has_block_error);
        assert_eq!(main.calls, vec!["LoginToSap"]);
        assert_eq!(f.literal_secrets.len(), 1);
        assert!(f.ui_actions >= 1);
        assert!(f.control_blocks >= 1);
        assert!(f.subflows.iter().find(|s| s.name == "LoginToSap").unwrap().has_action_error);
    }

    #[test]
    fn extracts_script_from_double_encoded_client_data() {
        let inner = serde_json::json!({"properties":{"definition": SCRIPT}}).to_string();
        let outer = serde_json::json!({ "wrapped": inner }).to_string();
        let s = extract_script(&outer).unwrap();
        assert!(s.contains("FUNCTION Main"));
    }

    #[test]
    fn non_robin_text_is_rejected() {
        assert!(extract_script("hello world").is_none());
    }
}

//! Design Mode: Cloud Flow and PAD templates.
//!
//! The cloud flow template is a valid Logic Apps / Power Automate workflow
//! definition shell with the Try / Catch / Finally structure, retry policies
//! and logging placeholders. The PAD template is a Robin skeleton.

use crate::config::Config;
use crate::models::*;
use serde_json::{json, Value};

fn tag(name: &str) -> String {
    name.replace(' ', "_")
}

/// Cloud flow definition skeleton with Try/Catch/Finally.
pub fn cloud_flow_template(sdd: &Sdd, cfg: &Config) -> Value {
    let retry = json!({"type": "fixed", "count": cfg.max_retry_count, "interval": "PT30S"});
    let mut try_actions = serde_json::Map::new();
    let mut prev: Option<String>;

    try_actions.insert(
        "Log_process_start".into(),
        log_action("Process Start", &sdd.process_name, &[]),
    );
    prev = Some("Log_process_start".to_string());

    for st in sdd.steps.iter().filter(|s| s.component.ends_with("_Main")) {
        let name = format!("Step_{}_{}", st.id, tag(&short(&st.text)));
        let run_after: Vec<String> = prev.iter().cloned().collect();
        let action = match st.kind {
            StepKind::Approval => json!({
                "type": "OpenApiConnection",
                "runAfter": run_after_map(&run_after, &["Succeeded"]),
                "metadata": {"description": st.text},
                "inputs": {"host": {"connectionName": "shared_approvals", "operationId": "CreateAnApprovalAndWaitForResponse", "apiId": "/providers/Microsoft.PowerApps/apis/shared_approvals"},
                           "parameters": {"approvalType": "Basic", "ApprovalCreationInput/title": st.text, "ApprovalCreationInput/assignedTo": "@parameters('TODO approver')"}}
            }),
            StepKind::Notification => json!({
                "type": "OpenApiConnection",
                "runAfter": run_after_map(&run_after, &["Succeeded"]),
                "metadata": {"description": st.text},
                "inputs": {"host": {"connectionName": "shared_office365", "operationId": "SendEmailV2", "apiId": "/providers/Microsoft.PowerApps/apis/shared_office365"},
                           "parameters": {"emailMessage/To": "TODO", "emailMessage/Subject": st.text, "emailMessage/Body": "TODO"}}
            }),
            StepKind::Api => json!({
                "type": "Http",
                "runAfter": run_after_map(&run_after, &["Succeeded"]),
                "metadata": {"description": st.text},
                "inputs": {"method": "GET", "uri": "@parameters('TODO base url')", "retryPolicy": retry.clone()}
            }),
            _ => json!({
                "type": "Compose",
                "runAfter": run_after_map(&run_after, &["Succeeded"]),
                "metadata": {"description": st.text},
                "inputs": format!("TODO implement: {}", st.text)
            }),
        };
        try_actions.insert(name.clone(), action);
        prev = Some(name);
    }

    if sdd.components.iter().any(|c| c.kind == ComponentKind::PadFlow) {
        let name = "Run_desktop_flow".to_string();
        let run_after: Vec<String> = prev.iter().cloned().collect();
        try_actions.insert(
            name.clone(),
            json!({
                "type": "OpenApiConnection",
                "runAfter": run_after_map(&run_after, &["Succeeded"]),
                "metadata": {"description": "Run the PAD flow for UI-driven steps"},
                "inputs": {"host": {"connectionName": "shared_uiflow", "operationId": "RunUIFlow_V2"},
                           "parameters": {"runMode": "attended", "runFlowName": "TODO desktop flow"},
                           "retryPolicy": retry.clone()}
            }),
        );
        prev = Some(name);
    }
    try_actions.insert(
        "Log_process_end".into(),
        log_action("Process End", &sdd.process_name, &prev.iter().cloned().collect::<Vec<_>>()),
    );

    let mut catch_actions = serde_json::Map::new();
    catch_actions.insert("Log_application_exception".into(), log_action("Application Exception", "@{result('Try')}", &[]));
    catch_actions.insert(
        "Notify_support".into(),
        json!({
            "type": "OpenApiConnection",
            "runAfter": {"Log_application_exception": ["Succeeded", "Failed"]},
            "inputs": {"host": {"connectionName": "shared_office365", "operationId": "SendEmailV2"},
                       "parameters": {"emailMessage/To": format!("@parameters('{}_{}_SupportMailbox')", sdd.publisher_prefix, crate::util::pascal_case(&sdd.process_name)),
                                      "emailMessage/Subject": format!("{} failed", sdd.process_name)}}
        }),
    );
    catch_actions.insert(
        "Terminate_failed".into(),
        json!({"type": "Terminate", "runAfter": {"Notify_support": ["Succeeded", "Failed"]},
               "inputs": {"runStatus": "Failed", "runError": {"code": "ApplicationException", "message": "@{result('Try')}"}}}),
    );

    let definition = json!({
        "$schema": "https://schema.management.azure.com/providers/Microsoft.Logic/schemas/2016-06-01/workflowdefinition.json#",
        "contentVersion": "1.0.0.0",
        "parameters": {"$connections": {"defaultValue": {}, "type": "Object"}, "$authentication": {"defaultValue": {}, "type": "SecureObject"}},
        "triggers": {"Trigger": {"type": "Request", "kind": "Button", "metadata": {"description": sdd.trigger}, "inputs": {"schema": {"type": "object", "properties": {}}}}},
        "actions": {
            "Try": {"type": "Scope", "runAfter": {}, "actions": try_actions},
            "Catch": {"type": "Scope", "runAfter": {"Try": ["Failed", "TimedOut"]}, "actions": catch_actions},
            "Finally": {"type": "Scope", "runAfter": {"Try": ["Succeeded", "Failed", "Skipped", "TimedOut"], "Catch": ["Succeeded", "Failed", "Skipped", "TimedOut"]},
                        "actions": {"Log_run_finished": log_action("Process End", "Run finished", &[])}}
        }
    });
    json!({"properties": {"displayName": format!("{}_Main", crate::util::pascal_case(&sdd.process_name)), "definition": definition, "connectionReferences": {}}})
}

fn short(text: &str) -> String {
    let t: String = text
        .split_whitespace()
        .take(4)
        .collect::<Vec<_>>()
        .join("_")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if t.is_empty() { "step".into() } else { t }
}

fn run_after_map(prev: &[String], statuses: &[&str]) -> Value {
    let mut m = serde_json::Map::new();
    for p in prev {
        m.insert(p.clone(), json!(statuses));
    }
    Value::Object(m)
}

fn log_action(event: &str, message: &str, run_after: &[String]) -> Value {
    json!({
        "type": "OpenApiConnection",
        "runAfter": run_after_map(run_after, &["Succeeded"]),
        "metadata": {"description": format!("Write '{event}' row to the process log table")},
        "inputs": {"host": {"connectionName": "shared_commondataserviceforapps", "operationId": "CreateRecord"},
                   "parameters": {"entityName": "processlogs", "item/event": event, "item/message": message}}
    })
}

/// PAD skeleton following the framework: Main orchestrates, subflows hold logic.
pub fn pad_template(sdd: &Sdd) -> String {
    let desktop: Vec<&StepSpec> = sdd.steps.iter().filter(|s| s.kind == StepKind::Desktop).collect();
    let mut s = String::new();
    s.push_str(&format!("# PAD template for {}\n", sdd.process_name));
    s.push_str("# Input variables: ApplicationUser (sensitive), ApplicationPassword (sensitive), TransactionId\n\n");
    s.push_str("FUNCTION Main GLOBAL\n    ON BLOCK ERROR\n        Variables.ClearTextFromVariable\n        RUN Cleanup\n    END\n    RUN Initialize\n");
    for (i, st) in desktop.iter().enumerate() {
        s.push_str(&format!("    # Step {}: {}\n    RUN Step{}\n", st.id, st.text, i + 1));
    }
    s.push_str("    RUN Cleanup\nEND FUNCTION\n\n");
    s.push_str("FUNCTION Initialize GLOBAL\n    ON BLOCK ERROR\n    END\n    # open applications, validate input variables\nEND FUNCTION\n\n");
    for (i, st) in desktop.iter().enumerate() {
        s.push_str(&format!(
            "FUNCTION Step{} GLOBAL\n    ON BLOCK ERROR\n        # capture screenshot, rethrow so the cloud flow Catch scope runs\n    END\n    # TODO: {}\nEND FUNCTION\n\n",
            i + 1, st.text
        ));
    }
    s.push_str("FUNCTION Cleanup GLOBAL\n    ON BLOCK ERROR\n    END\n    # close applications on success and failure paths\nEND FUNCTION\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::sdd::generate_sdd;
    use crate::inputs::parse_pdd;
    use crate::solution::{cloud::parse_cloud_flow, pad::parse_pad_script};

    #[test]
    fn templates_parse_with_our_own_parsers() {
        let cfg = Config::default();
        let pdd = parse_pdd(
            "Process Name: Inv\nProcess Steps:\n1. Log in to SAP and click Post\n2. Send approval to manager\n3. Send email notification\n",
            "x",
        );
        let sdd = generate_sdd(&pdd, &cfg);
        let json_text = cloud_flow_template(&sdd, &cfg).to_string();
        let flow = parse_cloud_flow("Inv_Main", "t.json", &json_text).unwrap();
        assert!(flow.parse_error.is_none());
        let mut names: Vec<_> = flow.top_level().map(|a| a.name.as_str()).collect();
        names.sort();
        assert_eq!(names, vec!["Catch", "Finally", "Try"]);
        let pad = parse_pad_script("Inv", "t", &pad_template(&sdd));
        assert!(pad.non_main_subflows() >= 3);
        assert!(pad.subflows.iter().all(|s| s.has_block_error));
    }
}

//! Design Mode: PDD -> SDD (machine-readable `sdd.json`).
//!
//! The SDD is the contract the Review Mode compares an uploaded solution
//! against: components, steps, environment variables, connection
//! references, exception matrix and logging events.

use crate::config::Config;
use crate::models::*;
use crate::util::{now_iso, pascal_case};
use std::collections::BTreeSet;

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_ascii_lowercase())
        .collect()
}

fn has_any(text: &str, keywords: &[&str]) -> bool {
    let lower = text.to_ascii_lowercase();
    let ws = words(text);
    keywords.iter().any(|kw| {
        if kw.contains(' ') || kw.contains('-') {
            lower.contains(kw)
        } else if kw.len() <= 3 {
            ws.iter().any(|w| w == kw)
        } else {
            ws.iter().any(|w| w.starts_with(kw))
        }
    })
}

/// Classify a PDD step into the kind of component that implements it.
pub fn classify_step(text: &str) -> StepKind {
    if has_any(text, &["approv", "sign-off", "sign off", "authoris", "authoriz"]) {
        StepKind::Approval
    } else if has_any(
        text,
        &[
            "notify", "notif", "send email", "send an email", "send mail", "email the", "alert",
            "inform", "send message", "send a message",
        ],
    ) {
        StepKind::Notification
    } else if has_any(
        text,
        &[
            "click", "sap", "log in", "login", "logon", "citrix", "mainframe", "desktop", "screen",
            "window", "keystroke", "type into", "enter into", "paste", "legacy", "gui", "ui",
        ],
    ) {
        StepKind::Desktop
    } else if has_any(
        text,
        &[
            "api", "http", "rest", "sharepoint", "dataverse", "teams", "onedrive", "graph",
            "database", "sql", "web service", "webservice", "endpoint", "upload", "download",
        ],
    ) {
        StepKind::Api
    } else {
        StepKind::Data
    }
}

/// Known connectors by system keyword: (keywords, connector id, purpose).
const CONNECTORS: &[(&[&str], &str, &str)] = &[
    (&["outlook", "email", "mail", "office365", "exchange"], "shared_office365", "Mailbox access and notifications"),
    (&["sharepoint"], "shared_sharepointonline", "Document and list storage"),
    (&["teams"], "shared_teams", "Team notifications"),
    (&["dataverse", "common data service"], "shared_commondataserviceforapps", "Dataverse tables"),
    (&["onedrive"], "shared_onedriveforbusiness", "File storage"),
    (&["excel"], "shared_excelonlinebusiness", "Excel Online workbooks"),
    (&["sql"], "shared_sql", "SQL Server access"),
];

fn connector_for(system: &str) -> Option<(&'static str, &'static str)> {
    let l = system.to_ascii_lowercase();
    CONNECTORS
        .iter()
        .find(|(keys, _, _)| keys.iter().any(|k| l.contains(k)))
        .map(|(_, c, p)| (*c, *p))
}

pub fn generate_sdd(pdd: &Pdd, cfg: &Config) -> Sdd {
    let pascal = pascal_case(&pdd.process_name);
    let prefix = cfg.publisher_prefix.clone();

    // --- steps -------------------------------------------------------------
    let main_name = format!("{pascal}_Main");
    let pad_name = format!("{pascal}_Desktop");
    let mut steps: Vec<StepSpec> = pdd
        .steps
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let kind = classify_step(text);
            StepSpec {
                id: i as u32 + 1,
                text: text.clone(),
                kind,
                component: if kind == StepKind::Desktop {
                    pad_name.clone()
                } else {
                    main_name.clone()
                },
            }
        })
        .collect();
    steps.shrink_to_fit();

    // --- components ----------------------------------------------------------
    let mut components = vec![ComponentSpec {
        name: main_name.clone(),
        kind: ComponentKind::CloudFlow,
        role: "Orchestrator".into(),
        description: format!(
            "Cloud flow that triggers and orchestrates {} with Try/Catch/Finally and logging.",
            pdd.process_name
        ),
    }];
    if steps.iter().any(|s| s.kind == StepKind::Desktop) {
        components.push(ComponentSpec {
            name: pad_name.clone(),
            kind: ComponentKind::PadFlow,
            role: "Desktop automation".into(),
            description: "Desktop flow handling UI-driven steps with reusable subflows.".into(),
        });
    }

    // --- connection references ---------------------------------------------
    let mut conn_refs: Vec<ConnRefSpec> = Vec::new();
    let mut seen: BTreeSet<&'static str> = BTreeSet::new();
    let mut add_conn = |connector: &'static str, purpose: &str, refs: &mut Vec<ConnRefSpec>| {
        if seen.insert(connector) {
            refs.push(ConnRefSpec {
                logical_name: format!("{prefix}_{connector}"),
                connector: connector.into(),
                purpose: purpose.into(),
            });
        }
    };
    for sys in &pdd.systems {
        if let Some((c, p)) = connector_for(sys) {
            add_conn(c, p, &mut conn_refs);
        }
    }
    if steps.iter().any(|s| s.kind == StepKind::Approval) {
        add_conn("shared_approvals", "Approval requests", &mut conn_refs);
    }
    if steps.iter().any(|s| s.kind == StepKind::Notification) {
        add_conn("shared_office365", "Mailbox access and notifications", &mut conn_refs);
    }
    // Dataverse holds the process log table.
    add_conn("shared_commondataserviceforapps", "Process log table", &mut conn_refs);

    // --- environment variables ---------------------------------------------
    let mut env_vars = vec![
        EnvVarSpec {
            schema_name: format!("{prefix}_{pascal}_MaxRetryCount"),
            var_type: "Number".into(),
            description: format!("Retry attempts for application exceptions (default {}).", cfg.max_retry_count),
        },
        EnvVarSpec {
            schema_name: format!("{prefix}_{pascal}_SupportMailbox"),
            var_type: "Text".into(),
            description: "Mailbox notified on exceptions.".into(),
        },
    ];
    for sys in &pdd.systems {
        let key = pascal_case(sys);
        let mentioned_in = |k: StepKind| {
            steps
                .iter()
                .any(|s| s.kind == k && s.text.to_ascii_lowercase().contains(&sys.to_ascii_lowercase()))
        };
        if mentioned_in(StepKind::Api) {
            env_vars.push(EnvVarSpec {
                schema_name: format!("{prefix}_{pascal}_{key}BaseUrl"),
                var_type: "Text".into(),
                description: format!("Base URL of {sys}."),
            });
        }
        if mentioned_in(StepKind::Desktop) {
            env_vars.push(EnvVarSpec {
                schema_name: format!("{prefix}_{pascal}_{key}Credential"),
                var_type: "Secret".into(),
                description: format!("Key Vault secret holding the {sys} credential."),
            });
        }
    }

    // --- exception matrix ----------------------------------------------------
    let mut matrix: Vec<ExceptionEntry> = Vec::new();
    let business: Vec<String> = if pdd.business_exceptions.is_empty() {
        vec!["Business rule violation".into()]
    } else {
        pdd.business_exceptions.clone()
    };
    for (i, d) in business.iter().enumerate() {
        matrix.push(ExceptionEntry {
            code: format!("BE-{:03}", i + 1),
            category: ExceptionCategory::Business,
            description: d.clone(),
            handling: "Log, notify business owner, mark transaction as business exception, continue with next transaction (no retry).".into(),
            retry: false,
            notify: true,
        });
    }
    let mut application: Vec<String> = pdd.application_exceptions.clone();
    for default in ["Application unavailable or timeout", "Unexpected system error"] {
        if !application.iter().any(|a| a.eq_ignore_ascii_case(default)) {
            application.push(default.into());
        }
    }
    for (i, d) in application.iter().enumerate() {
        matrix.push(ExceptionEntry {
            code: format!("AE-{:03}", i + 1),
            category: ExceptionCategory::Application,
            description: d.clone(),
            handling: format!(
                "Retry up to {} times, then log, notify support, clean up and fail the run.",
                cfg.max_retry_count
            ),
            retry: true,
            notify: true,
        });
    }

    let rules: Vec<String> = pdd.business_rules.clone();
    let overview = if pdd.description.is_empty() {
        format!("Automation of {}.", pdd.process_name)
    } else {
        pdd.description.clone()
    };

    Sdd {
        process_name: pdd.process_name.clone(),
        version: "1.0".into(),
        generated_at: now_iso(),
        publisher_prefix: prefix,
        overview,
        trigger: pdd
            .trigger
            .clone()
            .unwrap_or_else(|| "Manual (button) trigger".into()),
        systems: pdd.systems.clone(),
        components,
        steps,
        business_rules: rules,
        environment_variables: env_vars,
        connection_references: conn_refs,
        exception_matrix: matrix,
        logging_events: vec![
            "Process Start".into(),
            "Process End".into(),
            "Transaction Start".into(),
            "Transaction End".into(),
            "Business Exception".into(),
            "Application Exception".into(),
        ],
    }
}

/// Human-readable SDD.
pub fn sdd_markdown(sdd: &Sdd) -> String {
    use crate::util::md_cell;
    let mut s = String::new();
    s.push_str(&format!("# Software Design Document: {}\n\n", sdd.process_name));
    s.push_str(&format!(
        "Version {} | Generated {}\n\n## 1. Overview\n\n{}\n\n## 2. Trigger\n\n{}\n\n",
        sdd.version, sdd.generated_at, sdd.overview, sdd.trigger
    ));
    if !sdd.systems.is_empty() {
        s.push_str("## 3. Systems\n\n");
        for x in &sdd.systems {
            s.push_str(&format!("- {x}\n"));
        }
        s.push('\n');
    }
    s.push_str("## 4. Components\n\n| Component | Type | Role |\n|---|---|---|\n");
    for c in &sdd.components {
        let kind = match c.kind {
            ComponentKind::CloudFlow => "Cloud flow",
            ComponentKind::PadFlow => "Desktop flow (PAD)",
        };
        s.push_str(&format!("| {} | {} | {} |\n", c.name, kind, md_cell(&c.role)));
    }
    s.push_str("\n## 5. Process Steps\n\n| # | Step | Type | Implemented in |\n|---|---|---|---|\n");
    for st in &sdd.steps {
        s.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            st.id,
            md_cell(&st.text),
            st.kind.label(),
            st.component
        ));
    }
    if !sdd.business_rules.is_empty() {
        s.push_str("\n## 6. Business Rules\n\n");
        for (i, r) in sdd.business_rules.iter().enumerate() {
            s.push_str(&format!("{}. {}\n", i + 1, r));
        }
    }
    s.push_str("\n## 7. Environment Variables\n\n| Schema name | Type | Description |\n|---|---|---|\n");
    for e in &sdd.environment_variables {
        s.push_str(&format!("| {} | {} | {} |\n", e.schema_name, e.var_type, md_cell(&e.description)));
    }
    s.push_str("\n## 8. Connection References\n\n| Logical name | Connector | Purpose |\n|---|---|---|\n");
    for c in &sdd.connection_references {
        s.push_str(&format!("| {} | {} | {} |\n", c.logical_name, c.connector, md_cell(&c.purpose)));
    }
    s.push_str("\n## 9. Logging Events\n\n");
    for e in &sdd.logging_events {
        s.push_str(&format!("- {e}\n"));
    }
    s.push_str("\nSee `exception_matrix.md` for exception handling and `development_framework.md` for standards.\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::parse_pdd;

    fn pdd() -> Pdd {
        parse_pdd(
            "Process Name: Invoice Processing\nSystems: Outlook, SAP, SharePoint\nTrigger: Email arrives\nProcess Steps:\n1. Read the invoice email\n2. Log in to SAP and click Post\n3. Upload the PDF to SharePoint\n4. Send approval request to the manager\n5. Send email notification to the requester\nBusiness Exceptions:\n- Duplicate invoice\nApplication Exceptions:\n- SAP login failure\n",
            "x",
        )
    }

    #[test]
    fn classifies_steps() {
        assert_eq!(classify_step("Send approval request to the manager"), StepKind::Approval);
        assert_eq!(classify_step("Send email notification"), StepKind::Notification);
        assert_eq!(classify_step("Log in to SAP and click Post"), StepKind::Desktop);
        assert_eq!(classify_step("Upload the PDF to SharePoint"), StepKind::Api);
        assert_eq!(classify_step("Validate invoice number"), StepKind::Data);
    }

    #[test]
    fn sdd_has_expected_shape() {
        let sdd = generate_sdd(&pdd(), &Config::default());
        assert_eq!(sdd.components.len(), 2);
        assert!(sdd.components.iter().any(|c| c.kind == ComponentKind::PadFlow));
        assert!(sdd.connection_references.iter().any(|c| c.connector == "shared_approvals"));
        assert!(sdd.environment_variables.iter().any(|e| e.var_type == "Secret"));
        assert!(sdd.exception_matrix.iter().any(|e| e.category == ExceptionCategory::Business && e.description == "Duplicate invoice"));
        assert!(sdd.exception_matrix.iter().any(|e| e.category == ExceptionCategory::Application && e.description == "SAP login failure"));
        assert!(sdd_markdown(&sdd).contains("Invoice Processing"));
    }
}

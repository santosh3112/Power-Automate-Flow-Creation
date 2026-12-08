//! Design Mode: process, business-exception and application-exception
//! flowcharts, emitted as Mermaid.

use crate::config::Config;
use crate::models::*;
use crate::util::mermaid_label;

fn node(id: &str, kind: StepKind, label: &str) -> String {
    let l = mermaid_label(label);
    match kind {
        StepKind::Approval => format!("    {id}{{\"{l}\"}}\n"),
        StepKind::Notification => format!("    {id}([\"{l}\"])\n"),
        StepKind::Desktop => format!("    {id}[[\"{l}\"]]\n"),
        StepKind::Api => format!("    {id}[/\"{l}\"/]\n"),
        StepKind::Data => format!("    {id}[\"{l}\"]\n"),
    }
}

/// Main process flow. Approval steps branch to a rejection path.
pub fn process_flowchart(sdd: &Sdd) -> String {
    let mut m = String::from("flowchart TD\n    Start([\"Start: ");
    m.push_str(&mermaid_label(&sdd.trigger));
    m.push_str("\"])\n");
    let mut prev = "Start".to_string();
    let mut needs_reject = false;
    for st in &sdd.steps {
        let id = format!("S{}", st.id);
        m.push_str(&node(&id, st.kind, &format!("{}. {}", st.id, st.text)));
        if st.kind == StepKind::Approval {
            m.push_str(&format!("    {prev} --> {id}\n"));
            m.push_str(&format!("    {id} -- Rejected --> Rejected\n"));
            needs_reject = true;
            m.push_str(&format!("    {id} -- Approved --> {id}_ok(( ))\n"));
            prev = format!("{id}_ok");
        } else {
            m.push_str(&format!("    {prev} --> {id}\n"));
            prev = id;
        }
    }
    m.push_str(&format!("    {prev} --> End([\"End: log process end\"])\n"));
    if needs_reject {
        m.push_str("    Rejected[\"Log business exception: approval rejected\"] --> End\n");
    }
    m.push_str("    classDef desktop fill:#fff4e5,stroke:#b26a00;\n    classDef api fill:#e8f1fb,stroke:#3b82d4;\n");
    for st in &sdd.steps {
        match st.kind {
            StepKind::Desktop => m.push_str(&format!("    class S{} desktop;\n", st.id)),
            StepKind::Api => m.push_str(&format!("    class S{} api;\n", st.id)),
            _ => {}
        }
    }
    m
}

/// One validation gate per business exception; each ends in log + notify, no retry.
pub fn business_exception_flowchart(sdd: &Sdd) -> String {
    let mut m = String::from(
        "flowchart TD\n    TS([\"Transaction start\"]) --> LS[\"Log transaction start\"]\n",
    );
    let mut prev = "LS".to_string();
    let ex: Vec<&ExceptionEntry> = sdd
        .exception_matrix
        .iter()
        .filter(|e| e.category == ExceptionCategory::Business)
        .collect();
    for (i, e) in ex.iter().enumerate() {
        let d = format!("D{i}");
        m.push_str(&format!(
            "    {prev} --> {d}{{\"{}: {}?\"}}\n",
            e.code,
            mermaid_label(&e.description)
        ));
        m.push_str(&format!("    {d} -- Yes --> H\n"));
        prev = d;
    }
    m.push_str(&format!("    {prev} -- No --> OK[\"Continue business processing\"]\n"));
    m.push_str("    OK --> TE[\"Log transaction end: success\"]\n");
    m.push_str("    H[\"Log business exception\"] --> N[\"Notify business owner\"]\n");
    m.push_str("    N --> MK[\"Mark transaction as Business Exception\"]\n");
    m.push_str("    MK --> TE2[\"Log transaction end: business exception\"]\n");
    m.push_str("    TE --> Next([\"Next transaction\"])\n    TE2 --> Next\n");
    m.push_str("    classDef bad fill:#fdecea,stroke:#c62828;\n    class H,N,MK bad;\n");
    m
}

/// Try / retry / Catch / Finally for application exceptions.
pub fn application_exception_flowchart(sdd: &Sdd, cfg: &Config) -> String {
    let mut m = String::from("flowchart TD\n    T([\"Try scope: run transaction\"]) --> R{\"Application exception?\"}\n");
    m.push_str("    R -- No --> OKP[\"Log transaction end: success\"]\n");
    m.push_str(&format!(
        "    R -- Yes --> RT{{\"Attempt < {} ?\"}}\n",
        cfg.max_retry_count
    ));
    m.push_str("    RT -- Yes --> W[\"Wait, reset application state\"] --> T\n");
    m.push_str("    RT -- No --> C[\"Catch scope\"]\n");
    m.push_str("    C --> L[\"Log application exception\"]\n");
    m.push_str("    L --> S[\"Capture screenshot / run details\"]\n");
    m.push_str("    S --> N[\"Notify support mailbox\"]\n");
    m.push_str("    N --> F[\"Finally scope: close applications, release resources\"]\n");
    m.push_str("    OKP --> F\n");
    m.push_str("    F --> E([\"Log process end, set final status\"])\n");
    let kinds: Vec<String> = sdd
        .exception_matrix
        .iter()
        .filter(|e| e.category == ExceptionCategory::Application)
        .map(|e| format!("{}: {}", e.code, mermaid_label(&e.description)))
        .collect();
    if !kinds.is_empty() {
        m.push_str(&format!(
            "    R -. covers .-> K[\"{}\"]\n",
            kinds.join("<br/>")
        ));
    }
    m.push_str("    classDef bad fill:#fdecea,stroke:#c62828;\n    class C,L,S,N bad;\n");
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::sdd::generate_sdd;
    use crate::inputs::parse_pdd;

    #[test]
    fn diagrams_are_nonempty_mermaid() {
        let pdd = parse_pdd(
            "Process Name: X\nProcess Steps:\n1. Read file\n2. Send approval to manager\nBusiness Exceptions:\n- Duplicate\n",
            "x",
        );
        let cfg = Config::default();
        let sdd = generate_sdd(&pdd, &cfg);
        for d in [
            process_flowchart(&sdd),
            business_exception_flowchart(&sdd),
            application_exception_flowchart(&sdd, &cfg),
        ] {
            assert!(d.starts_with("flowchart TD"));
        }
        assert!(process_flowchart(&sdd).contains("Rejected"));
        assert!(business_exception_flowchart(&sdd).contains("BE-001"));
    }
}

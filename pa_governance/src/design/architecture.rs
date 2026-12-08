//! Design Mode: architecture diagram (Mermaid).

use crate::models::*;
use crate::util::mermaid_label;

pub fn architecture_diagram(sdd: &Sdd) -> String {
    let mut m = String::from("flowchart LR\n");
    m.push_str(&format!(
        "    TRG([\"Trigger: {}\"])\n",
        mermaid_label(&sdd.trigger)
    ));
    m.push_str("    subgraph CLOUD[\"Power Automate cloud\"]\n");
    for (i, c) in sdd
        .components
        .iter()
        .filter(|c| c.kind == ComponentKind::CloudFlow)
        .enumerate()
    {
        m.push_str(&format!("        CF{i}[\"{} ({})\"]\n", c.name, mermaid_label(&c.role)));
    }
    m.push_str("    end\n");

    let pads: Vec<&ComponentSpec> = sdd
        .components
        .iter()
        .filter(|c| c.kind == ComponentKind::PadFlow)
        .collect();
    if !pads.is_empty() {
        m.push_str("    subgraph DESK[\"Unattended / attended machine\"]\n");
        for (i, c) in pads.iter().enumerate() {
            m.push_str(&format!("        PAD{i}[[\"{} ({})\"]]\n", c.name, mermaid_label(&c.role)));
        }
        m.push_str("    end\n");
    }

    m.push_str("    subgraph PLATFORM[\"Platform services\"]\n");
    m.push_str("        ENV[\"Environment variables\"]\n");
    m.push_str("        CONN[\"Connection references\"]\n");
    m.push_str("        LOG[(\"Process log table (Dataverse)\")]\n");
    m.push_str("    end\n");

    if !sdd.systems.is_empty() {
        m.push_str("    subgraph EXT[\"Target systems\"]\n");
        for (i, s) in sdd.systems.iter().enumerate() {
            m.push_str(&format!("        SYS{i}[\"{}\"]\n", mermaid_label(s)));
        }
        m.push_str("    end\n");
    }

    m.push_str("    TRG --> CF0\n");
    for i in 0..pads.len() {
        m.push_str(&format!("    CF0 -- run desktop flow --> PAD{i}\n"));
    }
    m.push_str("    CF0 --> LOG\n    CF0 -.-> ENV\n    CF0 -.-> CONN\n");
    for (i, s) in sdd.systems.iter().enumerate() {
        let lower = s.to_ascii_lowercase();
        let desktop = sdd
            .steps
            .iter()
            .any(|st| st.kind == StepKind::Desktop && st.text.to_ascii_lowercase().contains(&lower));
        if desktop && !pads.is_empty() {
            m.push_str(&format!("    PAD0 --> SYS{i}\n"));
        } else {
            m.push_str(&format!("    CF0 --> SYS{i}\n"));
        }
    }
    if !pads.is_empty() {
        m.push_str("    PAD0 --> LOG\n");
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::design::sdd::generate_sdd;
    use crate::inputs::parse_pdd;

    #[test]
    fn architecture_lists_components_and_systems() {
        let pdd = parse_pdd(
            "Process Name: Inv\nSystems: SAP, SharePoint\nProcess Steps:\n1. Log in to SAP and click Post\n2. Upload to SharePoint\n",
            "x",
        );
        let d = architecture_diagram(&generate_sdd(&pdd, &Config::default()));
        assert!(d.contains("Inv_Main") && d.contains("Inv_Desktop"));
        assert!(d.contains("PAD0 --> SYS0"));
        assert!(d.contains("CF0 --> SYS1"));
    }
}

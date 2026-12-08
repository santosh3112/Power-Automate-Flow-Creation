//! Design Mode: development framework document (standards the Review Mode checks).

use crate::config::Config;
use crate::models::*;

pub fn development_framework_markdown(sdd: &Sdd, cfg: &Config) -> String {
    let p = &sdd.publisher_prefix;
    let mut s = format!("# Development Framework: {}\n\n", sdd.process_name);
    s.push_str("This document defines the standards the uploaded solution is reviewed against. Every rule here maps to a control checked by `pa-governance review`.\n\n");

    s.push_str("## 1. Cloud flow structure\n\n");
    s.push_str("- One orchestrator flow per process, with a recognised trigger (the trigger named in the SDD).\n");
    s.push_str("- Top-level actions are grouped into three scopes, run in this order:\n");
    s.push_str("  - `Try`: all business logic.\n");
    s.push_str("  - `Catch`: `runAfter` the Try scope with `Failed` and `TimedOut`.\n");
    s.push_str("  - `Finally`: `runAfter` Try and Catch with every status (`Succeeded`, `Failed`, `Skipped`, `TimedOut`).\n");
    s.push_str("- The Catch scope must log the exception and notify support, then end with a Terminate action of status `Failed`.\n");
    s.push_str("- External calls (HTTP and connector actions) carry an explicit retry policy; the default is fixed, 3 attempts.\n");
    s.push_str("- Approvals use the Approvals connector and handle the Reject and Timeout outcomes.\n\n");

    s.push_str("## 2. Desktop flow (PAD) structure\n\n");
    s.push_str("- A `Main` subflow that only orchestrates; logic lives in reusable subflows (login, navigate, extract, post, close).\n");
    s.push_str("- Every subflow that touches an application contains an `ON BLOCK ERROR` handler.\n");
    s.push_str("- Credentials are passed in as sensitive input variables, never typed as literals.\n");
    s.push_str("- Applications are closed on both success and failure paths.\n\n");

    s.push_str("## 3. Exception framework\n\n");
    s.push_str("| Type | Rule | Retry |\n|---|---|---|\n");
    s.push_str("| Business | Validate, log, notify the business owner, continue with the next transaction | No |\n");
    s.push_str(&format!(
        "| Application | Retry up to {} times, then log, notify support, clean up and fail the run | Yes |\n\n",
        cfg.max_retry_count
    ));

    s.push_str("## 4. Logging standard\n\n");
    s.push_str("Each event writes one row to the process log table (Dataverse) with: timestamp, process name, run id, transaction id, event, status and message.\n\n");
    for e in &sdd.logging_events {
        s.push_str(&format!("- {e}\n"));
    }

    s.push_str("\n## 5. Security standard\n\n");
    s.push_str("- Every connector action uses a connection reference, never an embedded connection.\n");
    s.push_str("- Secrets live in environment variables of type Secret (Azure Key Vault), never in action inputs or desktop-flow literals.\n");
    s.push_str("- Actions handling sensitive data enable Secure Inputs and Secure Outputs.\n");
    s.push_str("- URLs and mailbox addresses are environment variables, not literals.\n\n");

    s.push_str("## 6. Naming standard\n\n");
    s.push_str(&format!(
        "- Environment variables: `{p}_<Process>_<Name>` (publisher prefix, underscore, PascalCase).\n"
    ));
    s.push_str(&format!(
        "- Connection references: `{p}_<connector>`.\n"
    ));
    s.push_str("- Flows: `<Process>_<Role>` in PascalCase, e.g. `InvoiceProcessing_Main`.\n");
    s.push_str("- Actions are renamed to describe what they do; auto-generated names such as `Compose 2` or `Condition` are not accepted.\n");
    s.push_str("- PAD subflows: PascalCase verb phrases such as `LoginToSap`.\n\n");

    s.push_str("## 7. Deployment standard\n\n");
    s.push_str("- Promote as a managed solution.\n");
    s.push_str("- Flows are turned on after import; connection references and environment variable values are set per environment.\n");
    s.push_str("- No review finding of Critical severity is open.\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::sdd::generate_sdd;
    use crate::inputs::parse_pdd;

    #[test]
    fn framework_mentions_prefix_and_retry() {
        let cfg = Config::default();
        let pdd = parse_pdd("Process Name: X\nProcess Steps:\n1. a step here\n", "x");
        let md = development_framework_markdown(&generate_sdd(&pdd, &cfg), &cfg);
        assert!(md.contains("pa_<Process>"));
        assert!(md.contains("Retry up to 3 times"));
    }
}

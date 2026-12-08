//! Review stage: Security Coverage.
//!
//! Verifies: connection references, credential storage, environment
//! variables, sensitive data masking.

use super::*;

pub fn review(ctx: &ReviewContext) -> CategoryResult {
    let flows = cloud_flows(ctx);
    let pads = &ctx.solution.pad_flows;
    if flows.is_empty() && pads.is_empty() {
        return CategoryResult::not_applicable(Category::SecurityStandards, "No flows in the solution");
    }
    let mut controls = Vec::new();

    // Connection references: every connector action goes through one.
    for f in &flows {
        let uses_connectors = f.actions.iter().any(|a| !a.api.is_empty())
            || f.trigger.as_ref().map(|t| !t.api.is_empty()).unwrap_or(false);
        if !uses_connectors {
            continue;
        }
        let missing: Vec<String> = f
            .connection_refs
            .iter()
            .filter(|(_, logical)| logical.is_none())
            .map(|(k, _)| k.clone())
            .collect();
        let has_refs = !f.connection_refs.is_empty();
        controls.push(
            ctl("Connection References", &f.name, "connectors use connection references (not personal connections)", has_refs && missing.is_empty(), Severity::High,
                "Bind each connector to a solution connection reference")
                .title(format!("Connection references missing in {}", f.name))
                .detail(if missing.is_empty() { String::new() } else { format!("Unbound: {}", missing.join(", ")) }),
        );
    }
    if !flows.is_empty() && ctx.solution.conn_refs.is_empty() && flows.iter().any(|f| f.actions.iter().any(|a| !a.api.is_empty())) {
        controls.push(
            ctl("Connection References", "solution", "connection references are shipped in the solution", false, Severity::High,
                "Add the connection references to the solution so connections can be remapped per environment")
                .title("Solution contains no connection references"),
        );
    }

    // Credential storage: no literal secrets in cloud actions or PAD scripts.
    for f in &flows {
        let secrets: Vec<String> = f
            .actions
            .iter()
            .flat_map(|a| a.literal_secrets.iter().map(move |s| format!("{} {}", a.name, s)))
            .collect();
        controls.push(
            ctl("Credential Storage", &f.name, "no credentials or tokens stored as literals", secrets.is_empty(), Severity::Critical,
                "Move secrets into a Secret-type environment variable backed by Azure Key Vault")
                .title(format!("Literal credential in {}", f.name))
                .detail(if secrets.is_empty() { String::new() } else { secrets.into_iter().take(3).collect::<Vec<_>>().join("; ") }),
        );
    }
    for p in pads {
        controls.push(
            ctl("Credential Storage", &p.name, "no credentials stored as literals in the desktop flow", p.literal_secrets.is_empty(), Severity::Critical,
                "Pass credentials into the desktop flow as sensitive input variables from a Key Vault secret")
                .title(format!("Literal credential in desktop flow {}", p.name))
                .detail(p.literal_secrets.join("; ")),
        );
    }
    // Secret environment variables must not ship a plain default.
    let secret_with_default: Vec<&str> = ctx
        .solution
        .env_vars
        .iter()
        .filter(|e| e.var_type == crate::solution::manifest::EnvVarType::Secret && (e.has_default || e.has_value))
        .map(|e| e.schema_name.as_str())
        .collect();
    if ctx.solution.env_vars.iter().any(|e| e.var_type == crate::solution::manifest::EnvVarType::Secret) {
        controls.push(
            ctl("Credential Storage", "solution", "Secret environment variables carry no value in the exported solution", secret_with_default.is_empty(), Severity::High,
                "Remove default / current values from Secret environment variables before export")
                .title("Secret environment variable ships with a value")
                .detail(secret_with_default.join(", ")),
        );
    }
    // A solution that handles credentials should store them in a Secret env var.
    let handles_credentials = pads.iter().any(|p| p.mentions_credentials)
        || ctx.sdd.map(|s| s.environment_variables.iter().any(|e| e.var_type == "Secret")).unwrap_or(false);
    if handles_credentials {
        controls.push(
            ctl("Credential Storage", "solution", "credentials are stored in a Secret environment variable", ctx.solution.env_vars.iter().any(|e| e.var_type == crate::solution::manifest::EnvVarType::Secret), Severity::High,
                "Create a Secret-type environment variable (Azure Key Vault) for each credential")
                .title("No Secret environment variable for credentials"),
        );
    }

    // Environment variables: configuration is externalised and has a value to deploy.
    if !ctx.solution.env_vars.is_empty() {
        let unset: Vec<&str> = ctx
            .solution
            .env_vars
            .iter()
            .filter(|e| e.var_type != crate::solution::manifest::EnvVarType::Secret && !e.has_default && !e.has_value)
            .map(|e| e.schema_name.as_str())
            .collect();
        controls.push(
            ctl("Environment Variables", "solution", "every non-secret environment variable has a default or current value", unset.is_empty(), Severity::Medium,
                "Set a default value or provide a deployment settings value for each environment variable")
                .title("Environment variables without a value")
                .detail(unset.join(", ")),
        );
    } else {
        controls.push(
            ctl("Environment Variables", "solution", "configuration is held in environment variables", false, Severity::Medium,
                "Define environment variables for URLs, mailboxes, thresholds and secrets")
                .title("Solution defines no environment variables"),
        );
    }

    // Sensitive data masking: Secure Inputs / Outputs where credentials or tokens pass through.
    for f in &flows {
        let risky: Vec<_> = f
            .actions
            .iter()
            .filter(|a| {
                let t = a.inputs_text.to_ascii_lowercase();
                t.contains("authorization") || t.contains("password") || t.contains("secret") || t.contains("token")
                    || t.contains("ssn") || t.contains("iban") || t.contains("creditcard") || t.contains("apikey")
            })
            .collect();
        if risky.is_empty() {
            continue;
        }
        let unmasked: Vec<&str> = risky.iter().filter(|a| !a.secure_data).map(|a| a.name.as_str()).collect();
        controls.push(
            ctl("Sensitive Data Masking", &f.name, "actions handling secrets use Secure Inputs / Outputs", unmasked.is_empty(), Severity::High,
                "Turn on Secure Inputs and Secure Outputs for actions that carry credentials or personal data")
                .title(format!("Sensitive data not masked in {}", f.name))
                .detail(if unmasked.is_empty() { String::new() } else { format!("Unmasked: {}", unmasked.join(", ")) }),
        );
    }
    for p in pads {
        if p.mentions_credentials {
            controls.push(
                ctl("Sensitive Data Masking", &p.name, "credential variables are marked sensitive", p.uses_sensitive_variables, Severity::High,
                    "Mark credential input variables as Sensitive so they are masked in logs")
                    .title(format!("Sensitive variables not marked in {}", p.name)),
            );
        }
    }

    CategoryResult::from_controls(Category::SecurityStandards, controls, "No security controls applicable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::solution::{cloud::parse_cloud_flow, Solution};

    #[test]
    fn flags_literal_secret_and_missing_masking() {
        let mut sol = Solution::default();
        sol.cloud_flows.push(parse_cloud_flow("F", "f.json", crate::solution::cloud::tests_sample()).unwrap());
        let cfg = Config::default();
        let ctx = ReviewContext { solution: &sol, pdd: None, sdd: None, cfg: &cfg };
        let r = review(&ctx);
        assert!(r.controls.iter().any(|c| c.area == "Credential Storage" && !c.passed && c.severity == Severity::Critical));
        assert!(r.controls.iter().any(|c| c.area == "Sensitive Data Masking" && !c.passed));
    }
}

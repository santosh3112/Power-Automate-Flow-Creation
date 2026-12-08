//! Command line entry point for the Power Automate Governance Agent.
//!
//! Commands:
//!   design        PDD -> SDD, diagrams, exception matrix, framework, templates
//!   serve         upload UI in the browser (PDD upload, then solution ZIP upload)
//!   review        Solution ZIP -> completion %, maturity, reports, dashboard
//!   init-config   write the default scoring / naming configuration
//!   enhancement   add / list enhancement history
//!   incident      add / list incident history
//!   history       show the review history of a process
//!   knowledge     list processes / search the knowledge repository

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use pa_governance::config::Config;
use pa_governance::knowledge::Repository;
use pa_governance::models::{Pdd, Sdd};
use pa_governance::util::{pct, write_text};
use pa_governance::{design, inputs, report, review, solution};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "pa-governance", version, about = "Enterprise Power Automate Governance Agent")]
struct Cli {
    /// Scoring / naming configuration (JSON). Defaults to the built-in standards.
    #[arg(long, global = true)]
    config: Option<PathBuf>,

    /// Knowledge repository folder.
    #[arg(long, global = true, default_value = "knowledge_repo")]
    repo: PathBuf,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Design Mode: PDD in; SDD, architecture, flowcharts, exception matrix, framework and templates out.
    Design {
        /// PDD file (.md, .txt or .docx)
        #[arg(long)]
        pdd: PathBuf,
        /// Output folder
        #[arg(long, default_value = "output/design")]
        out: PathBuf,
        /// Do not record the process in the knowledge repository
        #[arg(long)]
        no_history: bool,
    },
    /// Review Mode: Power Automate solution ZIP in; reports, score and dashboard out.
    Review {
        /// Solution .zip (or an unpacked solution folder)
        #[arg(long)]
        zip: PathBuf,
        /// PDD file for Process Coverage
        #[arg(long)]
        pdd: Option<PathBuf>,
        /// sdd.json produced by `design` (or an edited copy) for SDD Coverage
        #[arg(long)]
        sdd: Option<PathBuf>,
        /// Output folder
        #[arg(long, default_value = "output/review")]
        out: PathBuf,
        /// Do not record the review in the knowledge repository
        #[arg(long)]
        no_history: bool,
        /// Exit with status 2 when overall completion is below this percentage
        #[arg(long)]
        fail_under: Option<u32>,
    },
    /// Upload UI: open a browser, upload a PDD, then upload the solution ZIP.
    Serve {
        /// Port to listen on (127.0.0.1 only)
        #[arg(long, default_value_t = 8080)]
        port: u16,
        /// Folder for uploads, generated files and the knowledge repository
        #[arg(long, default_value = "web_data")]
        data: PathBuf,
    },
    /// Write the default configuration file so weights and standards can be edited.
    InitConfig {
        #[arg(long, default_value = "pa_governance.config.json")]
        out: PathBuf,
    },
    /// Enhancement history.
    Enhancement {
        #[command(subcommand)]
        action: EnhancementAction,
    },
    /// Incident history.
    Incident {
        #[command(subcommand)]
        action: IncidentAction,
    },
    /// Show review, enhancement and incident history for one process.
    History {
        #[arg(long)]
        process: String,
    },
    /// List processes in the knowledge repository, or search it.
    Knowledge {
        /// Keyword to search for (all history of all processes). Omit to list processes.
        #[arg(long)]
        search: Option<String>,
    },
}

#[derive(Subcommand)]
enum EnhancementAction {
    Add {
        #[arg(long)]
        process: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        requested_by: String,
        #[arg(long, default_value = "Planned")]
        status: String,
        #[arg(long, default_value = "")]
        version: String,
    },
    List {
        #[arg(long)]
        process: String,
    },
}

#[derive(Subcommand)]
enum IncidentAction {
    Add {
        #[arg(long)]
        process: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "Medium")]
        severity: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        root_cause: String,
        #[arg(long, default_value = "")]
        resolution: String,
        #[arg(long, default_value = "Open")]
        status: String,
    },
    List {
        #[arg(long)]
        process: String,
    },
}

fn load_config(path: &Option<PathBuf>) -> Result<Config> {
    match path {
        Some(p) => Config::load(p),
        None => Ok(Config::default()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let cfg = load_config(&cli.config)?;

    match cli.command {
        Command::Design { pdd, out, no_history } => {
            let doc = inputs::load_pdd(&pdd)?;
            let output = design::run(&doc, &cfg, &out)?;
            println!("Design mode: {} ({} steps)", output.sdd.process_name, output.sdd.steps.len());
            println!(
                "  components: {}, environment variables: {}, connection references: {}, exceptions: {}",
                output.sdd.components.len(),
                output.sdd.environment_variables.len(),
                output.sdd.connection_references.len(),
                output.sdd.exception_matrix.len()
            );
            println!("Files written:");
            for f in &output.files {
                println!("  {}", f.display());
            }
            if !no_history {
                Repository::open(&cli.repo)?.record_design(&output.sdd, Some(&doc))?;
                println!("Knowledge repository updated: {}", cli.repo.display());
            }
            Ok(ExitCode::SUCCESS)
        }

        Command::Review { zip, pdd, sdd, out, no_history, fail_under } => {
            let pdd_doc: Option<Pdd> = pdd.as_deref().map(inputs::load_pdd).transpose()?;
            let sdd_doc: Option<Sdd> = sdd.as_deref().map(inputs::load_sdd).transpose()?;
            let sol = solution::load_solution(&zip)?;
            let result = review::run(&sol, pdd_doc.as_ref(), sdd_doc.as_ref(), &cfg);
            let files = report::write_all(&result, &out)?;

            println!("Review: {}", result.bot_name);
            println!(
                "  solution {} v{} | cloud flows {} | desktop flows {} | env vars {} | connection refs {}",
                result.solution.name,
                result.solution.version,
                result.solution.cloud_flows,
                result.solution.pad_flows,
                result.solution.environment_variables,
                result.solution.connection_references
            );
            println!();
            println!("  {:<22} {:>7} {:>9} {:>9}", "Category", "Weight", "Controls", "Coverage");
            for c in &result.score.categories {
                match c.coverage {
                    Some(cov) => println!("  {:<22} {:>6.0}% {:>4}/{:<4} {:>8}", c.label, c.weight, c.implemented, c.required, pct(cov)),
                    None => println!("  {:<22} {:>6.0}% {:>9} {:>9}", c.label, c.weight, "-", "N/A"),
                }
            }
            println!();
            println!("  Overall completion : {}%", result.score.overall_rounded);
            println!("  Maturity           : Level {} - {}", result.score.maturity.number(), result.score.maturity.label());
            println!(
                "  Deployment         : {}% ({})",
                result.deployment.readiness_pct.round(),
                if result.deployment.ready { "ready" } else { "not ready" }
            );
            println!("  Findings           : {}", result.findings.len());
            for b in &result.deployment.blockers {
                println!("    blocker: {b}");
            }
            println!("Files written:");
            for f in &files {
                println!("  {}", f.display());
            }
            if !no_history {
                Repository::open(&cli.repo)?.record_review(&result, sdd_doc.as_ref(), pdd_doc.as_ref())?;
                println!("Knowledge repository updated: {}", cli.repo.display());
            }
            if let Some(min) = fail_under {
                if result.score.overall_rounded < min {
                    eprintln!("overall completion {}% is below --fail-under {}%", result.score.overall_rounded, min);
                    return Ok(ExitCode::from(2));
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Command::Serve { port, data } => {
            pa_governance::web::serve(port, &data, cfg)?;
            Ok(ExitCode::SUCCESS)
        }

        Command::InitConfig { out } => {
            if out.exists() {
                bail!("{} already exists; delete it or choose another --out", out.display());
            }
            write_text(&out, &Config::default().to_json())?;
            println!("Wrote default configuration to {}", out.display());
            Ok(ExitCode::SUCCESS)
        }

        Command::Enhancement { action } => {
            let repo = Repository::open(&cli.repo)?;
            match action {
                EnhancementAction::Add { process, title, description, requested_by, status, version } => {
                    let r = repo.add_enhancement(&process, &title, &description, &requested_by, &status, &version)?;
                    println!("Recorded {} for '{}': {}", r.id, process, r.title);
                }
                EnhancementAction::List { process } => {
                    let list = repo.enhancements(&process);
                    if list.is_empty() {
                        println!("No enhancements recorded for '{process}'.");
                    }
                    for e in list {
                        println!("{} [{}] {} (v{}, requested by {})", e.id, e.status, e.title, e.version, e.requested_by);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Command::Incident { action } => {
            let repo = Repository::open(&cli.repo)?;
            match action {
                IncidentAction::Add { process, title, severity, description, root_cause, resolution, status } => {
                    let r = repo.add_incident(&process, &title, &severity, &description, &root_cause, &resolution, &status)?;
                    println!("Recorded {} for '{}': {}", r.id, process, r.title);
                }
                IncidentAction::List { process } => {
                    let list = repo.incidents(&process);
                    if list.is_empty() {
                        println!("No incidents recorded for '{process}'.");
                    }
                    for i in list {
                        println!("{} [{}] {} - {} (resolution: {})", i.id, i.status, i.severity, i.title, i.resolution);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Command::History { process } => {
            let repo = Repository::open(&cli.repo)?;
            if repo.profile(&process).is_none() && repo.reviews(&process).is_empty() {
                bail!("no history found for '{process}' in {}", cli.repo.display());
            }
            print!("{}", repo.process_markdown(&process));
            Ok(ExitCode::SUCCESS)
        }

        Command::Knowledge { search } => {
            let repo = Repository::open(&cli.repo)?;
            match search {
                Some(q) => {
                    let hits = repo.search(&q);
                    if hits.is_empty() {
                        println!("No matches for '{q}'.");
                    }
                    for h in hits {
                        println!("{h}");
                    }
                }
                None => {
                    let procs = repo.processes();
                    if procs.is_empty() {
                        println!("The repository at {} is empty.", cli.repo.display());
                    }
                    for p in procs {
                        let score = p
                            .latest_review
                            .as_ref()
                            .map(|r| format!("{}% (L{} {})", r.overall, r.maturity, r.maturity_label))
                            .unwrap_or_else(|| "not reviewed".into());
                        println!("{:<32} {}", p.process_name, score);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

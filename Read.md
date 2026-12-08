# Power Automate Governance Agent (Rust)

Enterprise governance agent for Power Automate. Code is in [`pa_governance/`](pa_governance/), split into one module per heading of the requirement (`PA_Structure.txt`).

## Modes

| Mode | Command | Input | Output |
|---|---|---|---|
| Design | `design` | PDD (`.md`, `.txt`, `.docx`) | `sdd.json`, `SDD.md`, architecture, 3 flowcharts (Mermaid), exception matrix (`.md`, `.csv`), development framework, cloud flow template, PAD template |
| Review | `review` | Solution `.zip` (or unpacked folder), optional PDD and `sdd.json` | `executive_summary.json`, `review_result.json`, `review_report.md`, `compliance_report.md`, `exception_analysis.md`, `dashboard.html` |
| Knowledge | `enhancement`, `incident`, `history`, `knowledge` | free text | per-process history, searchable repository |
| Config | `init-config` | none | editable weights, maturity bands, naming rules |

## Quick start

```powershell
cd pa_governance
cargo run -- design --pdd samples/invoice_pdd.md --out output/design
cargo run -- review --zip samples/InvoiceProcessing_Solution.zip `
    --pdd samples/invoice_pdd.md --sdd output/design/invoice-processing/sdd.json --out output/review
cargo run -- review --zip my_solution.zip --fail-under 76     # exit code 2 if below 76% (CI gate)
cargo run -- enhancement add --process "Invoice Processing" --title "Add duplicate check"
cargo run -- incident add --process "Invoice Processing" --title "SAP timeout" --severity High
cargo run -- knowledge --search timeout
cargo test
```

`--pdd` and `--sdd` are optional for `review`. Without them the PDD / SDD categories are marked N/A.

### Web UI (upload flow)

```powershell
cargo run -- serve --port 8080 --data web_data
```

Open `http://127.0.0.1:8080/` (localhost only):

1. Upload or paste your PDD (`.md`, `.txt`, `.docx`). The agent runs Design Mode and shows the flowchart, SDD, exception matrix and downloads.
2. Upload the solution ZIP on that page. The agent reviews it against your PDD and the generated SDD and opens the dashboard.
3. `/history` lists earlier sessions.



## Source layout

| File | Requirement heading |
|---|---|
| `src/inputs.rs` | Inputs: PDD / SDD |
| `src/config.rs` | Scoring weights, maturity bands, naming standards |
| `src/design/` (`sdd`, `flowcharts`, `architecture`, `exception_matrix`, `framework`, `templates`) | Design Mode |
| `src/solution/` (`extract`, `manifest`, `cloud`, `pad`) | Upload ZIP / Extract Solution |
| `src/review/process_coverage.rs` | 1. Process Coverage |
| `src/review/sdd_compare.rs` | Compare Against SDD |
| `src/review/cloud_review.rs` | 2. Cloud Flow Coverage |
| `src/review/pad_review.rs` | 3. PAD Coverage |
| `src/review/exception_review.rs` | 4. Exception Coverage |
| `src/review/logging_review.rs` | 5. Logging Coverage |
| `src/review/security_review.rs` | 6. Security Coverage |
| `src/review/naming_review.rs` | Review Naming Standards |
| `src/scoring.rs` | Scoring Framework, Completion Calculation, Maturity, Deployment Readiness |
| `src/report/` (`summary`, `markdown`, `dashboard`) | AI Review Report, Visual Dashboard |
| `src/knowledge.rs` | Enhancement / incident history, knowledge repository |
| `src/main.rs` | CLI |

## Scoring

Each review stage emits verifiable controls. Coverage = implemented / required.

| Category | Weight |
|---|---|
| PDD Coverage | 25% |
| SDD Coverage | 15% |
| Cloud Flow Design | 15% |
| PAD Design | 15% |
| Exception Framework | 15% |
| Logging Framework | 10% |
| Security Standards | 5% |

Maturity: 0-25 Initial Development, 26-50 Partially Implemented, 51-75 Ready For SIT, 76-90 Ready For UAT, 91-100 Production Ready.

A category that does not apply (no desktop flow, no PDD supplied) is excluded and its weight is redistributed over the rest. The report shows how much weight was assessed. The requirement's example (95/90/100/85/80/100/100) gives 92% and is covered by a unit test.

## Limits to be aware of

- PDD and SDD step matching is keyword similarity, not semantic understanding. Name actions after the PDD wording; unmatched steps show their best match in the report.
- PAD parsing targets the Robin script held in the workflow `ClientData`. It has been tested against synthetic exports only. Encrypted or unusual exports are reported as warnings, not scored.
- Architecture diagrams and flowcharts are generated outputs; they are not read back as review inputs. The SDD (`sdd.json`) is the design contract used for comparison.
- Naming compliance and deployment readiness are reported but carry no weight in the completion score, because the scoring framework defines none.

## Build note (OneDrive)

`pa_governance/.cargo/config.toml` sends build output to `C:/Users/SantoshS/pa_governance_target`. OneDrive syncing the default `target/` folder corrupted compiler metadata. Change or delete that file on another machine.

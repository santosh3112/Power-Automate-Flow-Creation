//! Enterprise Power Automate Governance Agent.
//!
//! Module layout mirrors the headings of the requirement document:
//!
//! | Heading                               | Module        |
//! |---------------------------------------|---------------|
//! | Inputs (Design Documents)             | `inputs`      |
//! | Configurable standards / framework    | `config`      |
//! | Design Mode (PDD -> SDD, diagrams...) | `design`      |
//! | Extract Solution (ZIP)                | `solution`    |
//! | Review Process + Assessment categories| `review`      |
//! | Scoring Framework + Maturity          | `scoring`     |
//! | AI Review Report + Visual Dashboard   | `report`      |
//! | Maintain enhancement/incident history | `knowledge`   |
//! | Upload UI (PDD, solution ZIP)         | `web`         |

pub mod config;
pub mod design;
pub mod inputs;
pub mod knowledge;
pub mod models;
pub mod report;
pub mod review;
pub mod scoring;
pub mod solution;
pub mod util;
pub mod web;

//! Upload UI: a small local web server.
//!
//! Flow (matches the requirement's procedure):
//!   1. user uploads (or pastes) a PDD           POST /design
//!   2. design mode runs; user sees the SDD,     GET  /session/<id>
//!      flowchart, exception matrix, downloads
//!   3. user uploads the solution ZIP            POST /session/<id>/review
//!   4. review mode runs against that PDD + SDD  GET  /session/<id>/dashboard
//!
//! Everything is stored under `<data>/sessions/<id>/`. The server binds to
//! 127.0.0.1 only; it has no authentication and is meant for local use.

pub mod multipart;
pub mod pages;

use crate::config::Config;
use crate::inputs;
use crate::knowledge::Repository;
use crate::models::ReviewResult;
use crate::util::{now_iso, slugify, write_text};
use crate::{design, report, review, solution};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use tiny_http::{Header, Method, Request, Response, Server};

const MAX_UPLOAD: u64 = 200 * 1024 * 1024;
static COUNTER: AtomicU32 = AtomicU32::new(0);

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
struct Meta {
    id: String,
    created_at: String,
    process_name: String,
    pdd_name: String,
    pdd_file: String,
    design_slug: String,
    design_files: Vec<String>,
    zip_name: Option<String>,
    review_slug: Option<String>,
    review_files: Vec<String>,
}

pub struct App {
    data: PathBuf,
    cfg: Config,
}

enum Reply {
    Html(u16, String),
    Redirect(String),
    File(Vec<u8>, &'static str),
}

pub fn serve(port: u16, data: &Path, cfg: Config) -> Result<()> {
    fs::create_dir_all(data.join("sessions")).with_context(|| format!("creating {}", data.display()))?;
    let addr = format!("127.0.0.1:{port}");
    let server = Server::http(&addr).map_err(|e| anyhow::anyhow!("cannot listen on {addr}: {e}"))?;
    let app = App { data: data.to_path_buf(), cfg };
    println!("Power Automate Governance Agent UI: http://{addr}/");
    println!("Data folder: {}", data.display());
    println!("Press Ctrl+C to stop.");
    for request in server.incoming_requests() {
        app.respond(request);
    }
    Ok(())
}

fn new_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{:x}{:03x}", ms, COUNTER.fetch_add(1, Ordering::Relaxed) % 4096)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_hexdigit())
}

fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 120
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn safe_upload_name(name: &str, default: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').to_string();
    if cleaned.is_empty() { default.to_string() } else { cleaned }
}

fn mime_for(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        _ => "text/plain; charset=utf-8",
    }
}

impl App {
    fn session_dir(&self, id: &str) -> PathBuf {
        self.data.join("sessions").join(id)
    }

    fn repo(&self) -> Result<Repository> {
        Repository::open(&self.data.join("knowledge_repo"))
    }

    fn load_meta(&self, id: &str) -> Option<Meta> {
        if !valid_id(id) {
            return None;
        }
        let t = fs::read_to_string(self.session_dir(id).join("meta.json")).ok()?;
        serde_json::from_str(&t).ok()
    }

    fn save_meta(&self, m: &Meta) -> Result<()> {
        write_text(&self.session_dir(&m.id).join("meta.json"), &serde_json::to_string_pretty(m)?)
    }

    fn recent(&self) -> Vec<(String, String)> {
        let mut v: Vec<Meta> = fs::read_dir(self.data.join("sessions"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| self.load_meta(&e.file_name().to_string_lossy()))
            .collect();
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        v.into_iter().take(10).map(|m| (m.process_name, m.id)).collect()
    }

    // ------------------------------------------------------------------

    fn respond(&self, mut request: Request) {
        let method = request.method().clone();
        let url = request.url().split('?').next().unwrap_or("/").to_string();
        let ctype = request
            .headers()
            .iter()
            .find(|h| h.field.equiv("Content-Type"))
            .map(|h| h.value.as_str().to_string())
            .unwrap_or_default();
        let len = request.body_length().unwrap_or(0) as u64;

        let reply = if len > MAX_UPLOAD {
            Reply::Html(413, pages::error("Upload is larger than the 200 MB limit.", "/", "Back"))
        } else {
            let mut body = Vec::new();
            if method == Method::Post {
                if let Err(e) = request.as_reader().take(MAX_UPLOAD + 1).read_to_end(&mut body) {
                    body.clear();
                    eprintln!("read error: {e}");
                }
            }
            match self.route(&method, &url, &ctype, &body) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{method} {url}: {e:#}");
                    Reply::Html(400, pages::error(&format!("{e:#}"), "/", "Start again"))
                }
            }
        };
        let _ = send(request, reply);
    }

    fn route(&self, method: &Method, url: &str, ctype: &str, body: &[u8]) -> Result<Reply> {
        let segs: Vec<&str> = url.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
        match (method, segs.as_slice()) {
            (Method::Get, []) => Ok(Reply::Html(200, pages::home(&self.recent()))),
            (Method::Get, ["history"]) => Ok(Reply::Html(200, pages::history(&self.repo()?))),
            (Method::Post, ["design"]) => self.post_design(ctype, body),
            (Method::Get, ["session", id]) => self.get_design(id),
            (Method::Post, ["session", id, "review"]) => self.post_review(id, ctype, body),
            (Method::Get, ["session", id, "dashboard"]) => self.get_dashboard(id),
            (Method::Get, ["session", id, "files", kind, rest @ ..]) if !rest.is_empty() => self.get_file(id, kind, rest),
            _ => Ok(Reply::Html(404, pages::error("Page not found.", "/", "Home"))),
        }
    }

    fn post_design(&self, ctype: &str, body: &[u8]) -> Result<Reply> {
        let boundary = multipart::boundary(ctype).context("expected a form upload")?;
        let parts = multipart::parse(body, &boundary)?;
        let file = parts.iter().find(|p| p.name == "pdd" && p.has_file());
        let text = parts.iter().find(|p| p.name == "pdd_text").map(|p| p.text()).filter(|t| !t.is_empty());

        let (pdd_name, pdd_file, bytes): (String, String, Vec<u8>) = match (file, text) {
            (Some(f), _) => {
                let n = safe_upload_name(f.filename.as_deref().unwrap_or(""), "pdd.md");
                (n.clone(), n, f.data.clone())
            }
            (None, Some(t)) => ("pasted PDD".into(), "pasted_pdd.md".into(), t.into_bytes()),
            (None, None) => {
                return Ok(Reply::Html(
                    400,
                    pages::error("No PDD received. Choose a PDD file or paste its text.", "/", "Back"),
                ))
            }
        };

        let id = new_id();
        let dir = self.session_dir(&id);
        fs::create_dir_all(dir.join("pdd"))?;
        let pdd_path = dir.join("pdd").join(&pdd_file);
        fs::write(&pdd_path, &bytes)?;

        let result = (|| -> Result<Meta> {
            let pdd = inputs::load_pdd(&pdd_path)?;
            let out = design::run(&pdd, &self.cfg, &dir.join("design"))?;
            let slug = slugify(&out.sdd.process_name);
            let base = dir.join("design").join(&slug);
            let files: Vec<String> = out
                .files
                .iter()
                .filter_map(|p| p.strip_prefix(&base).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .collect();
            self.repo()?.record_design(&out.sdd, Some(&pdd))?;
            Ok(Meta {
                id: id.clone(),
                created_at: now_iso(),
                process_name: out.sdd.process_name.clone(),
                pdd_name: pdd_name.clone(),
                pdd_file: pdd_file.clone(),
                design_slug: slug,
                design_files: files,
                ..Default::default()
            })
        })();

        match result {
            Ok(meta) => {
                self.save_meta(&meta)?;
                Ok(Reply::Redirect(format!("/session/{id}")))
            }
            Err(e) => {
                let _ = fs::remove_dir_all(&dir);
                Ok(Reply::Html(400, pages::error(&format!("The PDD could not be processed: {e:#}"), "/", "Back")))
            }
        }
    }

    fn sdd_path(&self, m: &Meta) -> PathBuf {
        self.session_dir(&m.id).join("design").join(&m.design_slug).join("sdd.json")
    }

    fn get_design(&self, id: &str) -> Result<Reply> {
        let Some(m) = self.load_meta(id) else {
            return Ok(Reply::Html(404, pages::error("Project not found.", "/", "Home")));
        };
        let sdd = inputs::load_sdd(&self.sdd_path(&m))?;
        Ok(Reply::Html(200, pages::design(&m.id, &sdd, &m.design_files, m.review_slug.is_some(), &m.pdd_name)))
    }

    fn post_review(&self, id: &str, ctype: &str, body: &[u8]) -> Result<Reply> {
        let Some(mut m) = self.load_meta(id) else {
            return Ok(Reply::Html(404, pages::error("Project not found.", "/", "Home")));
        };
        let back = format!("/session/{id}");
        let boundary = multipart::boundary(ctype).context("expected a form upload")?;
        let parts = multipart::parse(body, &boundary)?;
        let Some(zip) = parts.iter().find(|p| p.name == "zip" && p.has_file()) else {
            return Ok(Reply::Html(400, pages::error("No solution ZIP received.", &back, "Back")));
        };
        if !zip.data.starts_with(b"PK") {
            return Ok(Reply::Html(
                400,
                pages::error("That file is not a ZIP archive. Export the solution from Power Apps and upload the .zip.", &back, "Back"),
            ));
        }
        let zip_name = safe_upload_name(zip.filename.as_deref().unwrap_or(""), "solution.zip");
        let dir = self.session_dir(id);
        let zip_path = dir.join("solution.zip");
        fs::write(&zip_path, &zip.data)?;

        let run = (|| -> Result<(ReviewResult, Vec<String>)> {
            let pdd = inputs::load_pdd(&dir.join("pdd").join(&m.pdd_file))?;
            let sdd = inputs::load_sdd(&self.sdd_path(&m))?;
            let sol = solution::load_solution(&zip_path)?;
            let result = review::run(&sol, Some(&pdd), Some(&sdd), &self.cfg);
            let written = report::write_all(&result, &dir.join("review"))?;
            let base = dir.join("review").join(slugify(&result.bot_name));
            let files = written
                .iter()
                .filter_map(|p| p.strip_prefix(&base).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .collect();
            self.repo()?.record_review(&result, Some(&sdd), Some(&pdd))?;
            Ok((result, files))
        })();

        match run {
            Ok((result, files)) => {
                m.zip_name = Some(zip_name);
                m.review_slug = Some(slugify(&result.bot_name));
                m.review_files = files;
                self.save_meta(&m)?;
                Ok(Reply::Redirect(format!("/session/{id}/dashboard")))
            }
            Err(e) => Ok(Reply::Html(
                400,
                pages::error(&format!("The solution could not be reviewed: {e:#}"), &back, "Upload a different ZIP"),
            )),
        }
    }

    fn get_dashboard(&self, id: &str) -> Result<Reply> {
        let Some(m) = self.load_meta(id) else {
            return Ok(Reply::Html(404, pages::error("Project not found.", "/", "Home")));
        };
        let Some(slug) = &m.review_slug else {
            return Ok(Reply::Redirect(format!("/session/{id}")));
        };
        let path = self.session_dir(id).join("review").join(slug).join("review_result.json");
        let result: ReviewResult = serde_json::from_str(&fs::read_to_string(&path)?)?;
        let (top, bottom) = pages::dashboard_frame(id, &m.pdd_name, m.zip_name.as_deref().unwrap_or("solution.zip"), &m.review_files);
        Ok(Reply::Html(200, report::dashboard::html_with(&result, &top, &bottom)))
    }

    fn get_file(&self, id: &str, kind: &str, rest: &[&str]) -> Result<Reply> {
        let Some(m) = self.load_meta(id) else {
            return Ok(Reply::Html(404, pages::error("Project not found.", "/", "Home")));
        };
        let slug = match kind {
            "design" => Some(m.design_slug.clone()),
            "review" => m.review_slug.clone(),
            _ => None,
        };
        let Some(slug) = slug else {
            return Ok(Reply::Html(404, pages::error("File not found.", "/", "Home")));
        };
        if rest.len() > 3 || !rest.iter().all(|s| safe_segment(s)) {
            return Ok(Reply::Html(404, pages::error("File not found.", "/", "Home")));
        }
        let mut path = self.session_dir(id).join(kind).join(slug);
        for s in rest {
            path.push(s);
        }
        match fs::read(&path) {
            Ok(bytes) => Ok(Reply::File(bytes, mime_for(rest[rest.len() - 1]))),
            Err(_) => Ok(Reply::Html(404, pages::error("File not found.", "/", "Home"))),
        }
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("static header is valid")
}

fn send(request: Request, reply: Reply) -> std::io::Result<()> {
    match reply {
        Reply::Html(status, html) => request.respond(
            Response::from_string(html)
                .with_status_code(status)
                .with_header(header("Content-Type", "text/html; charset=utf-8"))
                .with_header(header("X-Content-Type-Options", "nosniff")),
        ),
        Reply::Redirect(to) => request.respond(
            Response::from_string("")
                .with_status_code(303)
                .with_header(header("Location", &to)),
        ),
        Reply::File(bytes, mime) => request.respond(
            Response::from_data(bytes)
                .with_header(header("Content-Type", mime))
                .with_header(header("X-Content-Type-Options", "nosniff")),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_and_path_validation() {
        assert!(valid_id("19a3f00b1c2"));
        assert!(!valid_id("../x"));
        assert!(!valid_id(""));
        assert!(safe_segment("sdd.json"));
        assert!(!safe_segment(".."));
        assert!(!safe_segment("a/b"));
        assert!(!safe_segment("a b"));
    }

    #[test]
    fn upload_names_are_sanitised() {
        assert_eq!(safe_upload_name("C:\\docs\\My PDD (v2).docx", "x"), "My_PDD__v2_.docx");
        assert_eq!(safe_upload_name("../../evil.md", "x"), "evil.md");
        assert_eq!(safe_upload_name("", "pdd.md"), "pdd.md");
        assert_eq!(safe_upload_name("...", "pdd.md"), "pdd.md");
    }

    #[test]
    fn ids_are_unique() {
        assert_ne!(new_id(), new_id());
    }
}

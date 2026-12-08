//! HTML pages for the upload UI. Everything is static HTML + CSS (no scripts);
//! all dynamic text goes through `html_escape`.

use crate::knowledge::Repository;
use crate::models::*;
use crate::util::{html_escape as e, pct};

const CSS: &str = "\
body{font:14px/1.6 -apple-system,'Segoe UI',system-ui,sans-serif;color:#1f2328;background:#fff;margin:0}\
main{max-width:900px;margin:0 auto;padding:24px 20px 40px}\
h1{font-size:22px;margin:8px 0 4px}h2{font-size:16px;margin:28px 0 10px;border-bottom:1px solid #e5e7eb;padding-bottom:4px}\
.muted{color:#57606a}a{color:#3b82d4;text-decoration:none}a:hover{text-decoration:underline}\
nav.top{display:flex;justify-content:space-between;border-bottom:1px solid #e5e7eb;padding:10px 20px;background:#f7f8fa}\
nav.top span{font-weight:600}\
.steps{display:flex;gap:8px;flex-wrap:wrap;margin:14px 0 18px;padding:0;list-style:none}\
.steps li{padding:4px 10px;border:1px solid #e5e7eb;border-radius:14px;font-size:12px;color:#57606a;background:#fff}\
.steps li.done{border-color:#2e7d32;color:#2e7d32}.steps li.now{border-color:#3b82d4;color:#3b82d4;font-weight:600}\
.card{background:#f7f8fa;border:1px solid #e5e7eb;border-radius:6px;padding:16px 20px;margin:12px 0}\
table{border-collapse:collapse;width:100%}th,td{text-align:left;padding:6px 8px;border-bottom:1px solid #e5e7eb;vertical-align:top}\
th{font-size:12px;color:#57606a;font-weight:600}.num{text-align:right;white-space:nowrap}\
input[type=file],textarea{width:100%;box-sizing:border-box;padding:8px;border:1px solid #e5e7eb;border-radius:4px;background:#fff;font:inherit}\
textarea{font-family:Consolas,monospace;font-size:12px;min-height:120px}\
button{background:#3b82d4;color:#fff;border:0;border-radius:4px;padding:8px 18px;font:inherit;cursor:pointer;margin-top:10px}\
.err{border-color:#c62828;background:#fdecea}.err h2{border:0;color:#c62828;margin-top:0}\
pre{background:#fff;border:1px solid #e5e7eb;border-radius:4px;padding:10px;overflow:auto;font-size:12px}\
.tag{display:inline-block;padding:0 6px;border-radius:3px;font-size:12px;border:1px solid #e5e7eb;background:#fff}\
footer{margin-top:36px;padding-top:10px;border-top:1px solid #e5e7eb;text-align:center;font-size:12px;color:#57606a}";

/// Shared head + navigation. `step` is 1-4 for the workflow indicator, 0 for none.
fn page(title: &str, step: u8, body: &str) -> String {
    let labels = ["1 Upload PDD", "2 Design generated", "3 Upload solution ZIP", "4 Review dashboard"];
    let mut steps = String::new();
    if step > 0 {
        steps.push_str("<ol class=\"steps\">");
        for (i, l) in labels.iter().enumerate() {
            let n = i as u8 + 1;
            let class = if n < step { "done" } else if n == step { "now" } else { "" };
            steps.push_str(&format!("<li class=\"{class}\">{l}</li>"));
        }
        steps.push_str("</ol>");
    }
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{}</title><style>{CSS}</style></head><body>\
<nav class=\"top\"><span>Power Automate Governance Agent</span><span><a href=\"/\">New project</a> &nbsp; <a href=\"/history\">History</a></span></nav>\
<main>{steps}{body}<footer>Made with IBM Bob</footer></main></body></html>",
        e(title)
    )
}

pub fn error(message: &str, back_href: &str, back_label: &str) -> String {
    page(
        "Error",
        0,
        &format!(
            "<div class=\"card err\"><h2>Something went wrong</h2><p>{}</p><p><a href=\"{}\">{}</a></p></div>",
            e(message),
            e(back_href),
            e(back_label)
        ),
    )
}

/// Step 1: upload the PDD.
pub fn home(recent: &[(String, String)]) -> String {
    let mut b = String::from(
        "<h1>Upload a PDD</h1><p class=\"muted\">The agent converts the PDD into an SDD, flowcharts, exception matrix and templates. \
You then upload the Power Automate solution ZIP and it is reviewed against that design.</p>\
<form method=\"post\" action=\"/design\" enctype=\"multipart/form-data\"><div class=\"card\">\
<p><strong>Process Definition Document</strong> (.md, .txt or .docx)</p>\
<input type=\"file\" name=\"pdd\" accept=\".md,.txt,.docx,.markdown\">\
<p class=\"muted\">or paste the PDD text:</p>\
<textarea name=\"pdd_text\" placeholder=\"Process Name: ...&#10;Process Steps:&#10;1. ...\"></textarea>\
<button type=\"submit\">Generate design</button></div></form>\
<h2>Expected PDD layout</h2><pre>Process Name: Invoice Processing\nDescription: ...\nTrigger: Email arrives in the AP mailbox\nSystems: Outlook, SAP, SharePoint\n\nProcess Steps:\n1. Read the invoice email\n2. Validate the invoice number\n\nBusiness Rules:\n- Invoices above 10000 need manager approval\n\nBusiness Exceptions:\n- Duplicate invoice\n\nApplication Exceptions:\n- SAP login failure</pre>\
<p class=\"muted\">Headings can be Markdown headings or plain lines ending with a colon. In a Word document use the same headings as paragraphs.</p>",
    );
    if !recent.is_empty() {
        b.push_str("<h2>Recent projects</h2><table><tr><th>Process</th><th>Open</th></tr>");
        for (name, id) in recent {
            b.push_str(&format!("<tr><td>{}</td><td><a href=\"/session/{}\">open</a></td></tr>", e(name), e(id)));
        }
        b.push_str("</table>");
    }
    page("Upload PDD", 1, &b)
}

fn kind_style(k: StepKind) -> (&'static str, &'static str) {
    match k {
        StepKind::Approval => ("#f3effc", "#7c5cd8"),
        StepKind::Notification => ("#eef7ee", "#2e7d32"),
        StepKind::Desktop => ("#fff4e5", "#b26a00"),
        StepKind::Api => ("#e8f1fb", "#3b82d4"),
        StepKind::Data => ("#f7f8fa", "#57606a"),
    }
}

/// Static SVG of the main process flow (top to bottom).
fn process_svg(sdd: &Sdd) -> String {
    let (w, bh, gap) = (560, 36, 22);
    let n = sdd.steps.len() + 2;
    let h = n * (bh + gap) + 8;
    let mut s = format!("<svg viewBox=\"0 0 {w} {h}\" width=\"100%\" role=\"img\" aria-label=\"Process flow\">");
    let mut y = 4;
    let draw = |label: &str, fill: &str, stroke: &str, rx: usize, y: usize, last: bool, s: &mut String| {
        let t: String = label.chars().take(70).collect();
        let t = if label.chars().count() > 70 { format!("{t}...") } else { t };
        s.push_str(&format!(
            "<rect x=\"40\" y=\"{y}\" width=\"{}\" height=\"{bh}\" rx=\"{rx}\" fill=\"{fill}\" stroke=\"{stroke}\"/><text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"12\" fill=\"#1f2328\">{}</text>",
            w - 80, w / 2, y + 22, e(&t)
        ));
        if !last {
            let ax = w / 2;
            s.push_str(&format!(
                "<line x1=\"{ax}\" y1=\"{}\" x2=\"{ax}\" y2=\"{}\" stroke=\"#57606a\"/><polygon points=\"{},{} {},{} {ax},{}\" fill=\"#57606a\"/>",
                y + bh, y + bh + gap - 5, ax - 4, y + bh + gap - 6, ax + 4, y + bh + gap - 6, y + bh + gap
            ));
        }
    };
    draw(&format!("Start: {}", sdd.trigger), "#fff", "#1f2328", 18, y, false, &mut s);
    y += bh + gap;
    for st in &sdd.steps {
        let (fill, stroke) = kind_style(st.kind);
        draw(&format!("{}. {}", st.id, st.text), fill, stroke, 4, y, false, &mut s);
        y += bh + gap;
    }
    draw("End: log process end", "#fff", "#1f2328", 18, y, true, &mut s);
    s.push_str("</svg>");
    s
}

/// Step 2 (design generated) and the ZIP upload form for step 3.
pub fn design(id: &str, sdd: &Sdd, files: &[String], reviewed: bool, pdd_name: &str) -> String {
    let mut b = format!("<h1>{}</h1><p class=\"muted\">Design generated from <strong>{}</strong>. Version {}.</p>", e(&sdd.process_name), e(pdd_name), e(&sdd.version));

    b.push_str(&format!(
        "<form method=\"post\" action=\"/session/{}/review\" enctype=\"multipart/form-data\"><div class=\"card\">\
<p><strong>Upload the Power Automate solution ZIP</strong> to review it against this design</p>\
<input type=\"file\" name=\"zip\" accept=\".zip\" required>\
<button type=\"submit\">Review solution</button></div></form>",
        e(id)
    ));
    if reviewed {
        b.push_str(&format!("<p>A review already exists for this project: <a href=\"/session/{}/dashboard\">open the dashboard</a>.</p>", e(id)));
    }

    b.push_str("<h2>Process flowchart</h2><div class=\"card\">");
    b.push_str(&process_svg(sdd));
    b.push_str("<p class=\"muted\">Colours: orange = desktop, blue = API, purple = approval, green = notification. Mermaid sources for the process, business-exception and application-exception flowcharts are in the downloads below.</p></div>");

    b.push_str("<h2>Components</h2><table><tr><th>Component</th><th>Type</th><th>Role</th></tr>");
    for c in &sdd.components {
        let k = if c.kind == ComponentKind::CloudFlow { "Cloud flow" } else { "Desktop flow (PAD)" };
        b.push_str(&format!("<tr><td>{}</td><td>{k}</td><td>{}</td></tr>", e(&c.name), e(&c.role)));
    }
    b.push_str("</table><h2>Process steps</h2><table><tr><th>#</th><th>Step</th><th>Type</th><th>Implemented in</th></tr>");
    for s in &sdd.steps {
        b.push_str(&format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>", s.id, e(&s.text), s.kind.label(), e(&s.component)));
    }
    b.push_str("</table>");
    if !sdd.business_rules.is_empty() {
        b.push_str("<h2>Business rules</h2><ol>");
        for r in &sdd.business_rules {
            b.push_str(&format!("<li>{}</li>", e(r)));
        }
        b.push_str("</ol>");
    }
    b.push_str("<h2>Exception matrix</h2><table><tr><th>Code</th><th>Category</th><th>Exception</th><th>Handling</th></tr>");
    for x in &sdd.exception_matrix {
        let c = if x.category == ExceptionCategory::Business { "Business" } else { "Application" };
        b.push_str(&format!("<tr><td>{}</td><td>{c}</td><td>{}</td><td>{}</td></tr>", e(&x.code), e(&x.description), e(&x.handling)));
    }
    b.push_str("</table><h2>Environment variables and connections</h2><table><tr><th>Name</th><th>Kind</th><th>Purpose</th></tr>");
    for v in &sdd.environment_variables {
        b.push_str(&format!("<tr><td>{}</td><td>Env var ({})</td><td>{}</td></tr>", e(&v.schema_name), e(&v.var_type), e(&v.description)));
    }
    for c in &sdd.connection_references {
        b.push_str(&format!("<tr><td>{}</td><td>Connection ref</td><td>{}</td></tr>", e(&c.logical_name), e(&c.purpose)));
    }
    b.push_str("</table><h2>Downloads</h2><ul>");
    for f in files {
        b.push_str(&format!("<li><a href=\"/session/{}/files/design/{}\">{}</a></li>", e(id), e(f), e(f)));
    }
    b.push_str("</ul>");
    page("Design", 2, &b)
}

/// Navigation and source info placed above / below the dashboard.
pub fn dashboard_frame(id: &str, pdd_name: &str, zip_name: &str, files: &[String]) -> (String, String) {
    let top = format!(
        "<nav class=\"top\" style=\"margin:-32px -20px 16px\"><span>Power Automate Governance Agent</span><span>\
<a href=\"/session/{id}\">Design</a> &nbsp; <a href=\"/\">New project</a> &nbsp; <a href=\"/history\">History</a></span></nav>\
<div class=\"muted\" style=\"margin-bottom:8px\">Reviewed <strong>{zip}</strong> against <strong>{pdd}</strong> and the generated SDD.</div>",
        id = e(id),
        zip = e(zip_name),
        pdd = e(pdd_name)
    );
    let mut bottom = String::from("<h2>Reports</h2><ul>");
    for f in files {
        bottom.push_str(&format!("<li><a href=\"/session/{}/files/review/{}\">{}</a></li>", e(id), e(f), e(f)));
    }
    bottom.push_str("</ul>");
    (top, bottom)
}

pub fn history(repo: &Repository) -> String {
    let procs = repo.processes();
    let mut b = String::from("<h1>History</h1><p class=\"muted\">Review, enhancement and incident history kept in the knowledge repository.</p>");
    if procs.is_empty() {
        b.push_str("<p>No processes recorded yet.</p>");
    }
    for p in procs {
        b.push_str(&format!("<h2>{}</h2>", e(&p.process_name)));
        let reviews = repo.reviews(&p.process_name);
        if reviews.is_empty() {
            b.push_str("<p class=\"muted\">Not reviewed yet.</p>");
        } else {
            b.push_str("<table><tr><th>Date</th><th>Version</th><th class=\"num\">Completion</th><th>Maturity</th><th class=\"num\">Deploy</th><th class=\"num\">Findings</th></tr>");
            for r in reviews.iter().rev().take(10) {
                b.push_str(&format!(
                    "<tr><td>{}</td><td>{}</td><td class=\"num\">{}%</td><td>L{} {}</td><td class=\"num\">{}</td><td class=\"num\">{}</td></tr>",
                    e(&r.at), e(&r.solution_version), r.overall, r.maturity, e(&r.maturity_label), pct(r.deployment_readiness as f64), r.findings
                ));
            }
            b.push_str("</table>");
        }
        let enh = repo.enhancements(&p.process_name);
        let inc = repo.incidents(&p.process_name);
        if !enh.is_empty() || !inc.is_empty() {
            b.push_str("<ul>");
            for x in enh {
                b.push_str(&format!("<li>{} [{}] {}</li>", e(&x.id), e(&x.status), e(&x.title)));
            }
            for x in inc {
                b.push_str(&format!("<li>{} [{}] {}: {}</li>", e(&x.id), e(&x.status), e(&x.severity), e(&x.title)));
            }
            b.push_str("</ul>");
        }
    }
    page("History", 0, &b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::design::sdd::generate_sdd;
    use crate::inputs::parse_pdd;

    #[test]
    fn pages_escape_user_text_and_contain_no_scripts() {
        let pdd = parse_pdd("Process Name: <b>X</b>\nProcess Steps:\n1. Log in to SAP <script>alert(1)</script>\n", "x");
        let sdd = generate_sdd(&pdd, &Config::default());
        let html = design("abc", &sdd, &["sdd.json".into()], false, "p.md");
        assert!(!html.contains("<script"));
        assert!(!html.contains("<b>X</b>"));
        assert!(html.contains("&lt;b&gt;X&lt;/b&gt;"));
        assert!(html.contains("<svg"));
        assert!(home(&[]).contains("name=\"pdd\""));
        assert!(error("<i>bad</i>", "/", "Back").contains("&lt;i&gt;bad"));
    }
}

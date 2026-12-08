//! Visual Dashboard: a single self-contained static HTML file with
//! Overall Completion, PDD / SDD / Exception / Logging / Security coverage and
//! Deployment Readiness, rendered as inline SVG gauges and bars (no scripts).

use super::summary::cov;
use crate::models::*;
use crate::util::{html_escape, pct};

fn colour(p: f64) -> &'static str {
    if p >= 91.0 {
        "#2e7d32"
    } else if p >= 76.0 {
        "#3b82d4"
    } else if p >= 51.0 {
        "#b26a00"
    } else {
        "#c62828"
    }
}

fn gauge(label: &str, value: Option<f64>) -> String {
    match value {
        Some(v) => {
            let v = v.clamp(0.0, 100.0);
            let r = 42.0_f64;
            let c = 2.0 * std::f64::consts::PI * r;
            let dash = c * v / 100.0;
            format!(
                "<div class=\"gauge\"><svg viewBox=\"0 0 100 100\" width=\"110\" height=\"110\" role=\"img\" aria-label=\"{l}: {p}\"><circle cx=\"50\" cy=\"50\" r=\"42\" fill=\"none\" stroke=\"#e5e7eb\" stroke-width=\"10\"/><circle cx=\"50\" cy=\"50\" r=\"42\" fill=\"none\" stroke=\"{col}\" stroke-width=\"10\" stroke-dasharray=\"{d:.1} {c:.1}\" transform=\"rotate(-90 50 50)\"/><text x=\"50\" y=\"56\" text-anchor=\"middle\" font-size=\"20\" font-weight=\"600\" fill=\"#1f2328\">{p}</text></svg><div class=\"gl\">{l}</div></div>",
                l = html_escape(label),
                p = pct(v),
                col = colour(v),
                d = dash,
                c = c
            )
        }
        None => format!(
            "<div class=\"gauge\"><svg viewBox=\"0 0 100 100\" width=\"110\" height=\"110\" role=\"img\" aria-label=\"{l}: not assessed\"><circle cx=\"50\" cy=\"50\" r=\"42\" fill=\"none\" stroke=\"#e5e7eb\" stroke-width=\"10\"/><text x=\"50\" y=\"56\" text-anchor=\"middle\" font-size=\"16\" fill=\"#57606a\">N/A</text></svg><div class=\"gl\">{l}</div></div>",
            l = html_escape(label)
        ),
    }
}

fn bar_row(label: &str, weight: f64, value: Option<f64>) -> String {
    match value {
        Some(v) => format!(
            "<tr><td>{}</td><td class=\"num\">{:.0}%</td><td><div class=\"track\"><div class=\"fill\" style=\"width:{:.0}%;background:{}\"></div></div></td><td class=\"num\">{}</td></tr>",
            html_escape(label), weight, v.clamp(0.0, 100.0), colour(v), pct(v)
        ),
        None => format!(
            "<tr><td>{}</td><td class=\"num\">{:.0}%</td><td class=\"muted\">not assessed</td><td class=\"num\">N/A</td></tr>",
            html_escape(label), weight
        ),
    }
}

fn sev_class(s: Severity) -> &'static str {
    match s {
        Severity::Critical => "crit",
        Severity::High => "high",
        Severity::Medium => "med",
        Severity::Low => "low",
    }
}

pub fn html(r: &ReviewResult) -> String {
    html_with(r, "", "")
}

/// Dashboard with extra HTML (navigation, input sources, report links) placed
/// before and after the content. Callers must escape anything they pass in.
pub fn html_with(r: &ReviewResult, top: &str, bottom: &str) -> String {
    let mut h = String::new();
    h.push_str("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>");
    h.push_str(&html_escape(&format!("{} - Review Dashboard", r.bot_name)));
    h.push_str("</title><style>");
    h.push_str("body{font:14px/1.6 -apple-system,'Segoe UI',system-ui,sans-serif;color:#1f2328;background:#fff;margin:0}\
main{max-width:900px;margin:0 auto;padding:32px 20px}\
h1{font-size:22px;margin:0 0 4px}h2{font-size:16px;margin:28px 0 10px;border-bottom:1px solid #e5e7eb;padding-bottom:4px}\
.muted{color:#57606a}.sub{color:#57606a;margin-bottom:20px}\
.hero{display:flex;gap:24px;align-items:center;background:#f7f8fa;border:1px solid #e5e7eb;border-radius:6px;padding:16px 20px}\
.big{font-size:44px;font-weight:700;line-height:1}.lvl{font-size:15px}\
.gauges{display:flex;flex-wrap:wrap;gap:8px}.gauge{width:128px;text-align:center}.gl{font-size:12px;color:#57606a}\
table{border-collapse:collapse;width:100%}th,td{text-align:left;padding:6px 8px;border-bottom:1px solid #e5e7eb;vertical-align:top}\
th{font-size:12px;color:#57606a;font-weight:600}.num{text-align:right;white-space:nowrap}\
.track{background:#e5e7eb;border-radius:3px;height:10px;min-width:160px}.fill{height:10px;border-radius:3px}\
.tag{display:inline-block;padding:0 6px;border-radius:3px;font-size:12px;border:1px solid #e5e7eb;background:#f7f8fa}\
.crit{color:#c62828;border-color:#c62828}.high{color:#b26a00;border-color:#b26a00}.med{color:#3b82d4;border-color:#3b82d4}.low{color:#57606a}\
.ready{color:#2e7d32}.notready{color:#c62828}\
footer{margin-top:36px;padding-top:10px;border-top:1px solid #e5e7eb;text-align:center;font-size:12px;color:#57606a}");
    h.push_str("</style></head><body><main>");
    h.push_str(top);

    h.push_str(&format!("<h1>{}</h1>", html_escape(&r.bot_name)));
    h.push_str(&format!(
        "<div class=\"sub\">Solution review dashboard. Generated {}.</div>",
        html_escape(&r.generated_at)
    ));

    h.push_str(&format!(
        "<div class=\"hero\"><div class=\"big\" style=\"color:{}\">{}%</div><div><div class=\"lvl\"><strong>Overall completion</strong></div><div class=\"lvl\">Level {}: {}</div><div class=\"lvl {}\">Deployment readiness {}: {}</div></div></div>",
        colour(r.score.overall),
        r.score.overall_rounded,
        r.score.maturity.number(),
        r.score.maturity.label(),
        if r.deployment.ready { "ready" } else { "notready" },
        pct(r.deployment.readiness_pct),
        if r.deployment.ready { "ready" } else { "not ready" },
    ));

    h.push_str("<h2>Coverage</h2><div class=\"gauges\">");
    h.push_str(&gauge("Overall", Some(r.score.overall)));
    h.push_str(&gauge("PDD", r.coverage(Category::PddCoverage)));
    h.push_str(&gauge("SDD", r.coverage(Category::SddCoverage)));
    h.push_str(&gauge("Exception", r.coverage(Category::ExceptionFramework)));
    h.push_str(&gauge("Logging", r.coverage(Category::LoggingFramework)));
    h.push_str(&gauge("Security", r.coverage(Category::SecurityStandards)));
    h.push_str(&gauge("Deployment", Some(r.deployment.readiness_pct)));
    h.push_str("</div>");

    h.push_str("<h2>Score breakdown</h2><table><tr><th>Category</th><th class=\"num\">Weight</th><th>Coverage</th><th class=\"num\">%</th></tr>");
    for c in &r.score.categories {
        h.push_str(&bar_row(&c.label, c.weight, c.coverage));
    }
    h.push_str("</table>");
    h.push_str(&format!(
        "<p class=\"muted\">Cloud flow {} | PAD {} | Naming compliance {} | Weight assessed {}</p>",
        cov(r, Category::CloudFlowDesign),
        cov(r, Category::PadDesign),
        r.naming_compliance.map(pct).unwrap_or_else(|| "N/A".into()),
        pct(r.score.assessed_weight_pct)
    ));

    if !r.deployment.blockers.is_empty() {
        h.push_str("<h2>Deployment blockers</h2><ul>");
        for b in &r.deployment.blockers {
            h.push_str(&format!("<li>{}</li>", html_escape(b)));
        }
        h.push_str("</ul>");
    }

    h.push_str("<h2>Top findings</h2>");
    if r.findings.is_empty() {
        h.push_str("<p>No findings.</p>");
    } else {
        h.push_str("<table><tr><th>ID</th><th>Severity</th><th>Where</th><th>Finding</th></tr>");
        for f in r.findings.iter().take(15) {
            h.push_str(&format!(
                "<tr><td>{}</td><td><span class=\"tag {}\">{}</span></td><td>{}</td><td>{}</td></tr>",
                html_escape(&f.id),
                sev_class(f.severity),
                f.severity.label(),
                html_escape(&f.scope),
                html_escape(&f.title)
            ));
        }
        h.push_str("</table>");
        if r.findings.len() > 15 {
            h.push_str(&format!(
                "<p class=\"muted\">{} more in review_report.md.</p>",
                r.findings.len() - 15
            ));
        }
    }

    h.push_str("<h2>Recommended actions</h2><ol>");
    for rec in r.recommendations.iter().take(10) {
        h.push_str(&format!(
            "<li>{} <span class=\"tag {}\">{}</span></li>",
            html_escape(&rec.action),
            sev_class(rec.severity),
            rec.severity.label()
        ));
    }
    h.push_str("</ol>");

    h.push_str(bottom);
    h.push_str("<footer>Made with IBM Bob</footer></main></body></html>");
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::review;
    use crate::solution::Solution;

    #[test]
    fn dashboard_is_static_and_escaped() {
        let mut sol = Solution::default();
        sol.manifest.unique_name = "A<script>alert(1)</script>".into();
        let r = review::run(&sol, None, None, &Config::default());
        let h = html(&r);
        assert!(!h.contains("<script>"));
        assert!(h.contains("&lt;script&gt;"));
        assert!(h.contains("Overall completion"));
    }
}

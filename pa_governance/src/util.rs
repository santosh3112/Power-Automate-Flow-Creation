//! Small shared helpers: time, text normalisation, tokenising, file output.

use anyhow::{Context, Result};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Current UTC time as `YYYY-MM-DDTHH:MM:SSZ` (no external time crate needed).
pub fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant's days-to-civil algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `92.4` -> `"92%"`.
pub fn pct(value: f64) -> String {
    format!("{}%", value.round() as i64)
}

/// Lower-case alphanumerics only. Used for tolerant name comparison.
pub fn normalize_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// `"Invoice processing - AP"` -> `"invoice-processing-ap"`.
pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "process".into()
    } else {
        out
    }
}

/// `"invoice processing"` -> `"InvoiceProcessing"`.
pub fn pascal_case(s: &str) -> String {
    let mut out = String::new();
    for word in s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        "Process".into()
    } else {
        out
    }
}

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Make text safe for a Markdown table cell.
pub fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace(['\r', '\n'], " ")
}

/// Make text safe for a Mermaid quoted label.
pub fn mermaid_label(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '"' => '\'',
            '\r' | '\n' => ' ',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() > 70 {
        let short: String = trimmed.chars().take(67).collect();
        format!("{short}...")
    } else {
        trimmed.to_string()
    }
}

pub fn write_text(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("creating directory {}", parent.display()))?;
    }
    fs::write(path, content).with_context(|| format!("writing {}", path.display()))
}

/// Read a file as UTF-8, replacing invalid bytes and stripping a BOM.
pub fn read_text_lossy(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(bytes_to_text(&bytes))
}

pub fn bytes_to_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).to_string();
    text.trim_start_matches('\u{feff}').to_string()
}

const STOP_WORDS: &[&str] = &[
    "a", "an", "the", "and", "or", "of", "to", "in", "on", "for", "from", "with", "by", "is", "are",
    "be", "as", "at", "it", "its", "if", "then", "that", "this", "all", "any", "into", "per", "via",
    "will", "shall", "should", "must", "when", "each", "every", "bot", "robot",
];

/// Split into lower-case, stemmed, significant tokens. Handles camelCase,
/// snake_case and punctuation so `Send_an_email_(V2)` and "Send email"
/// share tokens.
pub fn tokens(text: &str) -> HashSet<String> {
    let text = preprocess(text);
    let text = text.as_str();
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && prev_lower && !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            cur.extend(ch.to_lowercase());
            prev_lower = ch.is_lowercase();
        } else {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
        .into_iter()
        .filter(|w| w.chars().count() >= 2)
        .filter(|w| !STOP_WORDS.contains(&w.as_str()))
        .filter(|w| !w.chars().all(|c| c.is_ascii_digit()))
        .filter(|w| !is_version_tag(w))
        .map(|w| canonical(&stem(&w)))
        .collect()
}

fn stem(word: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "ations", "ation", "ings", "ing", "ates", "ate", "ions", "ion", "ers", "er", "ed", "es", "s",
    ];
    let mut s = word.to_string();
    for suf in SUFFIXES {
        if s.ends_with(suf) && s.len() >= suf.len() + 3 {
            s.truncate(s.len() - suf.len());
            break;
        }
    }
    // "invoice" and "invoices" must meet at the same stem.
    if s.len() > 4 && s.ends_with('e') {
        s.pop();
    }
    // collapse a doubled trailing consonant ("formatt" -> "format")
    let b: Vec<char> = s.chars().collect();
    if b.len() > 3 && b[b.len() - 1] == b[b.len() - 2] && !"aeiou".contains(b[b.len() - 1]) {
        s.pop();
    }
    if s.len() > 4 && s.ends_with("at") {
        s.truncate(s.len() - 2);
    }
    s
}

/// Join multi-word verbs so Log in to SAP and LoginToSap share a token.
fn preprocess(text: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"(?i)\b(?:log|sign)[\s_-]*(?:in|on)\b").unwrap());
    re.replace_all(text, "login").to_string()
}

fn is_version_tag(w: &str) -> bool {
    let mut chars = w.chars();
    chars.next() == Some('v') && w.len() > 1 && chars.all(|c| c.is_ascii_digit())
}

/// Tiny synonym table so common automation vocabulary lines up.
fn canonical(stem: &str) -> String {
    if stem.starts_with("approv") {
        return "approv".into();
    }
    if stem.starts_with("notif") || stem.starts_with("alert") || stem.starts_with("inform") {
        return "notif".into();
    }
    if stem.starts_with("valid") || stem.starts_with("verif") || stem == "check" {
        return "valid".into();
    }
    if stem.starts_with("retriev")
        || stem.starts_with("fetch")
        || stem.starts_with("extract")
        || stem.starts_with("download")
        || stem == "read"
        || stem == "load"
    {
        return "get".into();
    }
    match stem {
        "mail" | "outlook" => "email",
        "above" | "exceed" | "over" | "greater" | "more" => "greater",
        "below" | "under" | "less" | "fewer" => "less",
        "logon" | "signin" => "login",
        "save" | "store" | "persist" | "write" | "upload" => "store",
        "audit" | "logg" => "log",
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_align_action_names_and_steps() {
        let a = tokens("Send_an_email_(V2)");
        let b = tokens("Send email notification to approver");
        assert!(a.contains("email") && b.contains("email"));
        assert!(a.contains("send") && b.contains("send"));
    }

    #[test]
    fn validate_and_validation_share_a_token() {
        assert_eq!(tokens("validate"), tokens("validation"));
    }

    #[test]
    fn slug_and_pascal() {
        assert_eq!(slugify("Invoice Processing - AP"), "invoice-processing-ap");
        assert_eq!(pascal_case("invoice processing"), "InvoiceProcessing");
    }

    #[test]
    fn iso_time_shape() {
        let t = now_iso();
        assert_eq!(t.len(), 20);
        assert!(t.ends_with('Z'));
    }
}

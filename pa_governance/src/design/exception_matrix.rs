//! Design Mode: exception matrix (Markdown + CSV).

use crate::models::*;
use crate::util::md_cell;

fn cat(c: ExceptionCategory) -> &'static str {
    match c {
        ExceptionCategory::Business => "Business",
        ExceptionCategory::Application => "Application",
    }
}

pub fn exception_matrix_markdown(sdd: &Sdd) -> String {
    let mut s = format!("# Exception Matrix: {}\n\n", sdd.process_name);
    s.push_str("| Code | Category | Exception | Handling | Retry | Notify |\n|---|---|---|---|---|---|\n");
    for e in &sdd.exception_matrix {
        s.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            e.code,
            cat(e.category),
            md_cell(&e.description),
            md_cell(&e.handling),
            if e.retry { "Yes" } else { "No" },
            if e.notify { "Yes" } else { "No" },
        ));
    }
    s.push_str(
        "\nBusiness exceptions are data or rule failures: they are never retried and the run continues with the next transaction.\n\
         Application exceptions are system failures: they are retried, then logged, notified and the run fails.\n",
    );
    s
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn exception_matrix_csv(sdd: &Sdd) -> String {
    let mut s = String::from("Code,Category,Exception,Handling,Retry,Notify\n");
    for e in &sdd.exception_matrix {
        s.push_str(&format!(
            "{},{},{},{},{},{}\n",
            e.code,
            cat(e.category),
            csv_field(&e.description),
            csv_field(&e.handling),
            e.retry,
            e.notify
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_quotes_commas() {
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("plain"), "plain");
    }
}

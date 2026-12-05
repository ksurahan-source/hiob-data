use crate::POLICY;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Violation {
    pub path: String,
    pub line: usize,
    pub table: String,
    pub op: String,
    pub owner_hint: String,
    pub snippet: String,
}
static TABLE_OP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\.(?:table|from)\(\s*["']([A-Za-z_][A-Za-z0-9_]*)["']\s*\)\s*\.\s*(insert|update|upsert|delete)\b"#).unwrap()
});
static TABLE_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\.(?:table|from)\(\s*["']([A-Za-z_][A-Za-z0-9_]*)["']\s*\)\s*$"#).unwrap()
});
static OP_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\.\s*(insert|update|upsert|delete)\b").unwrap());
pub fn owner(table: &str, op: &str) -> String {
    if let Some(p) = POLICY.exclusive.get(table) {
        return format!("exclusive→{p}");
    }
    let key = if matches!(op, "insert" | "upsert") {
        "create"
    } else {
        "update"
    };
    let group = POLICY
        .shared
        .get(table)
        .and_then(|r| r.get(key))
        .filter(|s| !s.is_empty())
        .map(|s| s.iter().cloned().collect::<Vec<_>>().join(", "))
        .unwrap_or_else(|| "?".into());
    format!("shared {key}→{{{group}}}")
}
pub fn scan(text: &str, path: &str) -> Vec<Violation> {
    if ["governor.py", "ownership.py", "audit_writes.py"]
        .iter()
        .any(|suffix| path.ends_with(suffix))
    {
        return vec![];
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<_> = normalized
        .split([
            '\n', '\u{000b}', '\u{000c}', '\u{001c}', '\u{001d}', '\u{001e}', '\u{0085}',
            '\u{2028}', '\u{2029}',
        ])
        .collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let mut push = |name: &str, op: &str, snippet: &str| {
            let table = name.to_lowercase();
            if POLICY.governs(&table) {
                out.push(Violation {
                    path: path.into(),
                    line: i + 1,
                    owner_hint: owner(&table, op),
                    table,
                    op: op.into(),
                    snippet: snippet.chars().take(100).collect(),
                });
            }
        };
        for m in TABLE_OP.captures_iter(line) {
            push(&m[1], &m[2], line.trim());
        }
        if let (Some(table), Some(op)) = (
            TABLE_END.captures(line),
            lines.get(i + 1).and_then(|n| OP_START.captures(n)),
        ) {
            let table = table[1].to_lowercase();
            let op = &op[1];
            if POLICY.governs(&table)
                && !out
                    .iter()
                    .rev()
                    .take_while(|v| v.line == i + 1)
                    .any(|v| v.table == table && v.op == op)
            {
                let snippet = format!("{} {}", line.trim(), lines[i + 1].trim());
                out.push(Violation {
                    path: path.into(),
                    line: i + 1,
                    owner_hint: owner(&table, op),
                    table,
                    op: op.into(),
                    snippet: snippet.chars().take(100).collect(),
                });
            }
        }
    }
    out
}
#[cfg(feature = "python")]
mod bindings {
    use super::*;
    use pyo3::prelude::*;
    #[pyfunction]
    fn owner_hint(table: &str, op: &str) -> String {
        owner(table, op)
    }
    #[pyfunction]
    fn scan_records<'py>(py: Python<'py>, text: &str, path: &str) -> PyResult<Bound<'py, PyAny>> {
        Ok(pythonize::pythonize(py, &scan(text, path))?)
    }
    #[pymodule]
    fn _audit_native(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_function(wrap_pyfunction!(owner_hint, m)?)?;
        m.add_function(wrap_pyfunction!(scan_records, m)?)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handles_multiline_timestamp_and_mixed_case_without_duplicates() {
        let v = scan(
            "db.table('RUN').update({}); db.table('run')\n.update({})\ndb.from('hook')\n .delete()",
            "src/jobs.rs",
        );
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].table, "run");
        assert_eq!(v[1].op, "delete");
        assert_eq!(v[1].line, 3);
        assert!(scan("d.table('run').insert(", "hiob_data/governor.py").is_empty());
    }
}

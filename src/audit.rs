use crate::POLICY;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[cfg_attr(
    feature = "python",
    pyo3::pyclass(frozen, get_all, eq, module = "hiob_data.audit_writes")
)]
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
pub(crate) mod bindings {
    use super::*;
    use pyo3::{prelude::*, types::PyFrozenSet};
    use std::{
        collections::HashSet,
        path::{Path, PathBuf},
    };

    #[pymethods]
    impl Violation {
        #[new]
        fn new(
            path: String,
            line: usize,
            table: String,
            op: String,
            owner_hint: String,
            snippet: String,
        ) -> Self {
            Self {
                path,
                line,
                table,
                op,
                owner_hint,
                snippet,
            }
        }
        fn format(&self) -> String {
            format!(
                "{}:{}  .table('{}').{}()  [{}]  {}",
                self.path, self.line, self.table, self.op, self.owner_hint, self.snippet
            )
        }
    }
    #[pyfunction(name = "_owner_hint")]
    fn owner_hint(table: &str, op: &str) -> String {
        owner(table, op)
    }
    #[pyfunction(signature=(text,path="<mem>"))]
    fn scan_source(text: &str, path: &str) -> Vec<Violation> {
        scan(text, path)
    }
    #[pyfunction]
    fn scan_paths(paths: Vec<PathBuf>) -> Vec<Violation> {
        let mut result = Vec::new();
        for path in paths {
            crate::audit_cli::collect(&path, true, &mut result);
        }
        result
    }
    #[pyfunction]
    fn load_allowlist(path: PathBuf) -> PyResult<HashSet<String>> {
        Ok(crate::audit_cli::load_allowlist(Some(&path))?)
    }
    #[pyfunction(signature=(v,*,root=None))]
    fn violation_key(v: &Violation, root: Option<PathBuf>) -> String {
        let p = Path::new(&v.path);
        let relative = root
            .map(|r| {
                let root = r.canonicalize().unwrap_or(r);
                let absolute = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
                absolute
                    .strip_prefix(root)
                    .map(Path::to_owned)
                    .unwrap_or_else(|_| p.file_name().unwrap_or_default().into())
            })
            .unwrap_or_else(|| p.to_owned());
        format!("{}:{}:{}:{}", relative.display(), v.line, v.table, v.op)
    }
    #[pyfunction(signature=(argv=None))]
    fn main(py: Python<'_>, argv: Option<Vec<String>>) -> PyResult<u8> {
        let args = match argv {
            Some(a) => a,
            None => py
                .import("sys")?
                .getattr("argv")?
                .extract::<Vec<String>>()?
                .into_iter()
                .skip(1)
                .collect(),
        };
        let mut output = Vec::new();
        let status = crate::audit_cli::run(args.into_iter(), &mut output)?;
        py.import("sys")?
            .getattr("stdout")?
            .call_method1("write", (String::from_utf8_lossy(&output).as_ref(),))?;
        Ok(status)
    }
    pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add(
            "GOVERNED_TABLES",
            PyFrozenSet::new(m.py(), POLICY.exclusive.keys().chain(POLICY.shared.keys()))?,
        )?;
        let compile = m.py().import("re")?.getattr("compile")?;
        for (name, pattern) in [
            ("_WRITE_RE", TABLE_OP.as_str()),
            ("_TABLE_OPEN_RE", TABLE_END.as_str()),
            ("_OP_ONLY_RE", OP_START.as_str()),
        ] {
            m.add(name, compile.call1((pattern,))?)?;
        }
        m.add_class::<Violation>()?;
        m.add_function(wrap_pyfunction!(owner_hint, m)?)?;
        m.add_function(wrap_pyfunction!(scan_source, m)?)?;
        m.add_function(wrap_pyfunction!(scan_paths, m)?)?;
        m.add_function(wrap_pyfunction!(load_allowlist, m)?)?;
        m.add_function(wrap_pyfunction!(violation_key, m)?)?;
        m.add_function(wrap_pyfunction!(main, m)?)?;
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

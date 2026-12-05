use crate::audit::{scan, Violation};
use std::{
    collections::HashSet,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

pub fn collect(path: &Path, explicit: bool, out: &mut Vec<Violation>) {
    if path.components().any(|part| {
        matches!(
            part.as_os_str().to_str(),
            Some("__pycache__" | ".git" | "node_modules" | ".venv" | "target")
        )
    }) {
        return;
    }
    if path.is_file()
        && (explicit || matches!(path.extension().and_then(|s| s.to_str()), Some("py" | "rs")))
    {
        if let Ok(text) = fs::read_to_string(path) {
            out.extend(scan(&text, &path.to_string_lossy()));
        }
    } else if path.is_dir() && (explicit || !path.is_symlink()) {
        if let Ok(entries) = fs::read_dir(path) {
            let mut children: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
            children.sort();
            for child in children {
                collect(&child, false, out);
            }
        }
    }
}

fn allowed(v: &Violation, keys: &HashSet<String>, root: Option<&Path>) -> bool {
    let path = Path::new(&v.path);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let relative = match root {
        None => v.path.clone(),
        Some(root) => path
            .canonicalize()
            .ok()
            .and_then(|p| p.strip_prefix(root).ok().map(Path::to_owned))
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.to_string()),
    };
    let short = if root.is_some() {
        relative.as_str()
    } else {
        &name
    };
    let suffix = format!("{}:{}:{}", v.line, v.table, v.op);
    let full = format!("{relative}:{suffix}");
    keys.contains(&full)
        || keys.contains(&format!("{short}:{}", v.line))
        || keys.contains(&format!("{name}:{suffix}"))
        || keys
            .iter()
            .any(|key| key.replace('\\', "/") == full.replace('\\', "/"))
}

pub fn run(mut args: impl Iterator<Item = String>, mut output: impl Write) -> io::Result<u8> {
    let (mut strict, mut allowlist, mut root, mut paths) = (false, None, None, Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--strict" => strict = true,
            "--allowlist" => allowlist = args.next(),
            "--root" => root = args.next().map(PathBuf::from),
            _ if !arg.starts_with("--") => paths.push(PathBuf::from(arg)),
            _ => (),
        }
    }
    let keys = load_allowlist(allowlist.as_ref().map(Path::new))?;
    let mut violations = Vec::new();
    if paths.is_empty() {
        paths.push(PathBuf::from("."));
    }
    for path in paths {
        collect(&path, true, &mut violations);
    }
    if violations.is_empty() {
        writeln!(output, "✅ governor 우회 raw write 없음")?;
        return Ok(0);
    }
    let root = root.map(|p| p.canonicalize().unwrap_or(p));
    let fresh: Vec<_> = violations
        .iter()
        .filter(|v| !allowed(v, &keys, root.as_deref()))
        .collect();
    let hits = violations.len() - fresh.len();
    writeln!(
        output,
        "⚠️  governed 테이블 raw write {}건 (allowlist 흡수 {hits} · 신규/미허용 {}):",
        violations.len(),
        fresh.len()
    )?;
    let shown = if strict && !keys.is_empty() {
        fresh.clone()
    } else {
        violations.iter().collect()
    };
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for v in shown {
        writeln!(
            output,
            "  {}:{}  .table('{}').{}()  [{}]  {}",
            v.path, v.line, v.table, v.op, v.owner_hint, v.snippet
        )?;
        if let Some((_, n)) = counts.iter_mut().find(|(k, _)| k == &v.table) {
            *n += 1
        } else {
            counts.push((&v.table, 1));
        }
    }
    counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    if !counts.is_empty() {
        writeln!(
            output,
            "  ── 테이블별: {}",
            counts
                .iter()
                .map(|(k, n)| format!("{k}={n}"))
                .collect::<Vec<_>>()
                .join(", ")
        )?;
    }
    if let Some(path) = allowlist {
        writeln!(
            output,
            "  ── allowlist: {path} ({} entries, hits={hits})",
            keys.len()
        )?;
    }
    Ok(if strict && !fresh.is_empty() { 1 } else { 0 })
}

pub fn load_allowlist(path: Option<&Path>) -> io::Result<HashSet<String>> {
    let keys: HashSet<String> = match path.filter(|p| p.is_file()) {
        Some(path) => fs::read_to_string(path)?
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
            .map(str::to_owned)
            .collect(),
        None => HashSet::new(),
    };
    Ok(keys)
}

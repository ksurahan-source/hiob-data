use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};
type Rule = BTreeMap<String, BTreeSet<String>>;

#[derive(Deserialize)]
pub struct Policy {
    pub exclusive: BTreeMap<String, String>,
    pub shared: BTreeMap<String, Rule>,
    pub create_only: BTreeMap<String, String>,
    pub tenancy_required: BTreeMap<String, String>,
    pub tenancy_strict: BTreeMap<String, String>,
}
pub static POLICY: LazyLock<Policy> = LazyLock::new(|| {
    serde_yaml_ng::from_str(include_str!("../ownership_manifest.yaml"))
        .expect("validated ownership manifest")
});
impl Policy {
    pub fn governs(&self, table: &str) -> bool {
        self.exclusive.contains_key(table) || self.shared.contains_key(table)
    }
    pub fn write_operation<'a>(&self, table: &str, op: &'a str) -> &'a str {
        match op {
            "insert" => "create",
            _ if self.create_only.contains_key(table) => op,
            "upsert" => "create",
            _ => "update",
        }
    }
    pub fn permits(&self, table: &str, op: &str, planet: &str) -> bool {
        let op = op.to_lowercase();
        let planet = planet.to_lowercase();
        if self.create_only.contains_key(table) && op != "create" {
            return false;
        }
        if let Some(owner) = self.exclusive.get(table) {
            return owner == &planet;
        }
        match self.shared.get(table) {
            None => true,
            Some(rule) => rule.get(&op).is_some_and(|owners| owners.contains(&planet)),
        }
    }
}
pub fn track(name: &str) -> &str {
    if name == "voice" {
        "voiceover"
    } else {
        name
    }
}
#[cfg(feature = "python")]
mod bindings {
    use super::*;
    use pyo3::{
        prelude::*,
        types::{PyDict, PyFrozenSet, PySet},
    };
    #[pyfunction]
    fn normalize_track(track: &str) -> &str {
        super::track(track)
    }
    #[pyfunction]
    fn is_governed_table(table: &str) -> bool {
        POLICY.governs(table)
    }
    #[pyfunction]
    fn write_operation(table: &str, op: &str) -> String {
        POLICY.write_operation(table, op).into()
    }
    #[pyfunction(signature=(table,op,planet))]
    fn can_write(table: &str, op: Option<&str>, planet: Option<&str>) -> bool {
        POLICY.permits(table, op.unwrap_or(""), planet.unwrap_or(""))
    }
    #[pymodule]
    fn ownership(m: &Bound<'_, PyModule>) -> PyResult<()> {
        crate::governor::register(m)?;
        let py = m.py();
        m.add("EXCLUSIVE_TABLES", POLICY.exclusive.clone())?;
        let shared = PyDict::new(py);
        for (table, rule) in &POLICY.shared {
            let row = PyDict::new(py);
            for (op, owners) in rule {
                row.set_item(op, PySet::new(py, owners)?)?;
            }
            shared.set_item(table, row)?;
        }
        m.add("SHARED_TABLES", shared)?;
        m.add(
            "CREATE_ONLY_TABLES",
            PyFrozenSet::new(py, POLICY.create_only.keys())?,
        )?;
        m.add(
            "TENANCY_TABLES",
            PyFrozenSet::new(
                py,
                POLICY
                    .tenancy_required
                    .keys()
                    .chain(POLICY.tenancy_strict.keys()),
            )?,
        )?;
        m.add(
            "GOVERNED_TABLES",
            PyFrozenSet::new(py, POLICY.exclusive.keys().chain(POLICY.shared.keys()))?,
        )?;
        m.add(
            "AUDIO_TRACKS",
            PySet::new(py, ["voice", "voiceover", "sfx", "music"])?,
        )?;
        m.add(
            "BEAT_BOUND_TRACKS",
            PySet::new(py, ["voice", "voiceover", "sfx"])?,
        )?;
        m.add_function(wrap_pyfunction!(normalize_track, m)?)?;
        m.add_function(wrap_pyfunction!(is_governed_table, m)?)?;
        m.add_function(wrap_pyfunction!(crate::query::execute_write, m)?)?;
        m.add_function(wrap_pyfunction!(crate::query::execute_scoped, m)?)?;
        m.add_function(wrap_pyfunction!(write_operation, m)?)?;
        m.add_function(wrap_pyfunction!(can_write, m)?)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_tables_have_one_effective_owner() {
        for (name, owner) in &POLICY.exclusive {
            if let Some(ops) = POLICY.shared.get(name) {
                for owners in ops.values() {
                    assert_eq!(owners, &BTreeSet::from([owner.clone()]));
                }
            }
            assert!(POLICY.permits(name, "create", owner));
            assert!(!POLICY.permits(name, "create", "unknown"));
        }
    }
    #[test]
    fn authorization_rules_distinguish_creation_from_mutation() {
        assert!(POLICY.permits("render_jobs", "update", "ATROPOS"));
        assert!(!POLICY.permits("render_jobs", "update", "hermes"));
        assert!(!POLICY.permits("ares_script_revisions", "delete", "atropos"));
        assert!(POLICY.permits("consent_log", "create", "hermes"));
        assert!(!POLICY.permits("consent_log", "delete", "hermes"));
        assert!(!POLICY.governs("other") && POLICY.permits("other", "create", "any"));
        assert_eq!(track("voice"), "voiceover");
    }
}
pub mod audit;
pub mod manifest;

#[cfg(feature = "python")]
mod query;

pub mod audit_cli;
#[cfg(feature = "python")]
mod governor;

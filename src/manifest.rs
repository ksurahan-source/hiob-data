use serde_json::Value;
pub fn parse(text: &str) -> Result<Value, String> {
    let value = serde_yaml_ng::from_str::<Value>(text).map_err(|e| e.to_string())?;
    if !value.is_object() {
        return Err("ownership manifest root must be a mapping".into());
    }
    Ok(value)
}
pub fn consent_owner(manifest: &Value) -> bool {
    let Some(ops) = manifest
        .pointer("/shared/consent_log")
        .and_then(Value::as_object)
    else {
        return false;
    };
    let hermes = |v: &Value| {
        v.as_array()
            .is_some_and(|a| a.len() == 1 && a[0] == "hermes")
    };
    ops.get("create").is_some_and(hermes) && ops.get("update").is_none_or(hermes)
}
#[cfg(feature = "python")]
mod bindings {
    use super::*;
    use pyo3::{
        exceptions::{PyAssertionError, PyValueError},
        prelude::*,
    };
    use pythonize::{depythonize, pythonize};
    #[pyfunction]
    fn manifest_path(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
        let source = py.import("hiob_data.ownership_ssot")?.getattr("__file__")?;
        py.import("pathlib")?
            .getattr("Path")?
            .call1((source,))?
            .call_method1("with_name", ("ownership_manifest.yaml",))
    }
    #[pyfunction]
    fn _minimal_yaml<'py>(py: Python<'py>, text: &str) -> PyResult<Bound<'py, PyAny>> {
        Ok(pythonize(py, &parse(text).map_err(PyValueError::new_err)?)?)
    }
    #[pyfunction]
    fn load_ownership_manifest(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
        let path = py
            .import("hiob_data.ownership_ssot")?
            .getattr("manifest_path")?
            .call0()?;
        let text = std::fs::read_to_string(path.extract::<std::path::PathBuf>()?)?;
        _minimal_yaml(py, &text)
    }
    #[pyfunction(signature=(manifest=None))]
    fn assert_consent_log_owner_hermes(
        py: Python<'_>,
        manifest: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let data = match manifest {
            Some(value) => depythonize(value)?,
            None => depythonize(&load_ownership_manifest(py)?)?,
        };
        if !consent_owner(&data) {
            return Err(PyAssertionError::new_err(
                "consent_log create and declared update owners must be Hermes alone",
            ));
        }
        Ok(())
    }
    #[pymodule]
    fn ownership_ssot(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_function(wrap_pyfunction!(manifest_path, m)?)?;
        m.add_function(wrap_pyfunction!(_minimal_yaml, m)?)?;
        m.add_function(wrap_pyfunction!(load_ownership_manifest, m)?)?;
        m.add_function(wrap_pyfunction!(assert_consent_log_owner_hermes, m)?)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn invalid_or_ambiguous_consent_ownership_cannot_pass() {
        for bad in [
            json!({}),
            json!({"shared":{"consent_log":"legacy"}}),
            json!({"shared":{"consent_log":{"create":["janus","hermes"]}}}),
            json!({"shared":{"consent_log":{"create":["hermes"],"update":["janus"]}}}),
        ] {
            assert!(!consent_owner(&bad));
        }
        assert!(consent_owner(
            &parse(include_str!("../ownership_manifest.yaml")).unwrap()
        ));
        assert!(parse("not a mapping").is_err());
        assert!(parse("shared: [").is_err());
    }
}

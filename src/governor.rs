use crate::POLICY;
use pyo3::{
    create_exception,
    exceptions::{PyPermissionError, PyRuntimeError, PyValueError},
    prelude::*,
    types::PyDict,
};
create_exception!(hiob_data, OwnershipError, PyPermissionError);
create_exception!(hiob_data, BindingError, PyValueError);

fn authorize(table: &str, op: &str, planet: &str) -> PyResult<()> {
    if POLICY.permits(table, op, planet) {
        Ok(())
    } else {
        Err(OwnershipError::new_err(format!(
            "{planet}는 {table}.{op} 권한 없음 (소유권 위반)"
        )))
    }
}
fn fields_copy<'py>(
    py: Python<'py>,
    fields: Option<&Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyDict>> {
    fields.map_or_else(|| Ok(PyDict::new(py)), |d| d.copy())
}
#[pyclass(subclass, module = "hiob_data.governor")]
pub struct DataGovernor {
    #[pyo3(get, name = "_c")]
    client: Py<PyAny>,
}
impl DataGovernor {
    fn insert<'py>(
        &self,
        py: Python<'py>,
        table: &str,
        row: &Bound<'py, PyDict>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.client
            .bind(py)
            .call_method1("table", (table,))?
            .call_method1("insert", (row,))?
            .call_method0("execute")?
            .getattr("data")
    }
    fn timeline<'py>(
        &self,
        py: Python<'py>,
        table: &str,
        row: &Bound<'py, PyDict>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let rows = self.insert(py, table, row)?;
        if !rows.is_truthy()? {
            return Err(PyRuntimeError::new_err(format!("{table} insert 빈 응답")));
        }
        rows.get_item(0)
    }
}
#[pymethods]
impl DataGovernor {
    #[new]
    fn new(client: Py<PyAny>) -> Self {
        Self { client }
    }
    fn _assert(&self, table: &str, op: &str, planet: &str) -> PyResult<()> {
        authorize(table, op, planet)
    }
    fn create_run<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        fields: &Bound<'py, PyDict>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("run", "create", planet)?;
        self.insert(py, "run", fields)?.get_item(0)
    }
    #[pyo3(signature=(planet,run_id,status,**extra))]
    fn update_run_status<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        run_id: &Bound<'py, PyAny>,
        status: &Bound<'py, PyAny>,
        extra: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("run", "update", planet)?;
        let row = PyDict::new(py);
        row.set_item("script_status", status)?;
        if let Some(extra) = extra {
            row.update(extra.as_mapping())?;
        }
        self.client
            .bind(py)
            .call_method1("table", ("run",))?
            .call_method1("update", (row,))?
            .call_method1("eq", ("id", run_id))?
            .call_method0("execute")?
            .getattr("data")
    }
    #[pyo3(signature=(planet,run_id,track,beat_index,**fields))]
    fn create_slot<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        run_id: &Bound<'py, PyAny>,
        track: &str,
        beat_index: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("slot", "create", planet)?;
        let track = crate::track(track);
        if matches!(track, "voiceover" | "sfx") && beat_index.is_none() {
            return Err(BindingError::new_err(format!(
                "{track} slot에 beat_index 없음 (P1 음소거 위험)"
            )));
        }
        let row = fields_copy(py, fields)?;
        row.set_item("run_id", run_id)?;
        row.set_item("track", track)?;
        row.set_item("beat_index", beat_index)?;
        self.insert(py, "slot", &row)?.get_item(0)
    }
    fn fill_slot<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        slot_id: &Bound<'py, PyAny>,
        artifact_id: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("slot", "update", planet)?;
        let row = PyDict::new(py);
        row.set_item("current_artifact_id", artifact_id)?;
        self.client
            .bind(py)
            .call_method1("table", ("slot",))?
            .call_method1("update", (row,))?
            .call_method1("eq", ("id", slot_id))?
            .call_method0("execute")?
            .getattr("data")
    }
    #[pyo3(signature=(planet,track_id,**fields))]
    fn create_clip<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        track_id: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("clip", "create", planet)?;
        let row = fields_copy(py, fields)?;
        row.set_item("track_id", track_id)?;
        self.insert(py, "clip", &row)?.get_item(0)
    }
    #[pyo3(signature=(planet,**fields))]
    fn create_timeline<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("timeline", "create", planet)?;
        self.timeline(py, "timeline", &fields_copy(py, fields)?)
    }
    #[pyo3(signature=(planet,timeline_id,**fields))]
    fn create_timeline_track<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        timeline_id: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("timeline_track", "create", planet)?;
        let row = fields_copy(py, fields)?;
        row.set_item("timeline_id", timeline_id)?;
        self.timeline(py, "timeline_track", &row)
    }
    #[pyo3(signature=(planet,workspace_id,user_id,consent_type,granted,**fields))]
    #[allow(clippy::too_many_arguments)]
    fn write_consent_log<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        workspace_id: &Bound<'py, PyAny>,
        user_id: &Bound<'py, PyAny>,
        consent_type: &Bound<'py, PyAny>,
        granted: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("consent_log", "create", planet)?;
        let clock = py.import("datetime")?;
        let utc = clock.getattr("timezone")?.getattr("utc")?;
        let timestamp = clock
            .getattr("datetime")?
            .call_method1("now", (utc,))?
            .call_method0("isoformat")?;
        let row = PyDict::new(py);
        row.set_item("workspace_id", workspace_id)?;
        row.set_item("user_id", user_id)?;
        row.set_item("consent_type", consent_type)?;
        row.set_item("granted", granted)?;
        row.set_item("recorded_at", timestamp)?;
        if let Some(extra) = fields {
            row.update(extra.as_mapping())?;
        }
        self.insert(py, "consent_log", &row)?.get_item(0)
    }
    #[pyo3(signature=(planet,workspace_id,account_id,system_user_id,**fields))]
    fn write_meta_ad_account<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        workspace_id: &Bound<'py, PyAny>,
        account_id: &Bound<'py, PyAny>,
        system_user_id: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("meta_ad_accounts", "create", planet)?;
        let row = fields_copy(py, fields)?;
        row.set_item("workspace_id", workspace_id)?;
        row.set_item("account_id", account_id)?;
        row.set_item("system_user_id", system_user_id)?;
        self.insert(py, "meta_ad_accounts", &row)?.get_item(0)
    }
    #[pyo3(signature=(planet,run_id,slot_id,**fields))]
    fn write_artifact<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        run_id: &Bound<'py, PyAny>,
        slot_id: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("artifact", "create", planet)?;
        let row = fields_copy(py, fields)?;
        let attributes = PyDict::new(py);
        if let Some(previous) = row.get_item("attributes")? {
            if previous.is_truthy()? {
                attributes.call_method1("update", (previous,))?;
            }
        }
        attributes.set_item("owner_planet", planet)?;
        row.set_item("attributes", attributes)?;
        row.set_item("run_id", run_id)?;
        if !slot_id.is_none() {
            row.set_item("slot_id", slot_id)?;
        }
        self.insert(py, "artifact", &row)?.get_item(0)
    }
    #[pyo3(signature=(planet,**fields))]
    fn write_hook<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("hook", "create", planet)?;
        let row = fields_copy(py, fields)?;
        match self
            .insert(py, "hook", &row)
            .and_then(|rows| rows.get_item(0))
        {
            Ok(result) => Ok(result),
            Err(error) => {
                let message = error.value(py).str()?.to_string().to_lowercase();
                let target = row.get_item("target")?;
                let Some(target) = target.filter(|v| !v.is_none()) else {
                    return Err(error);
                };
                if !message.contains("column") && !message.contains("does not exist") {
                    return Err(error);
                }
                row.del_item("target")?;
                let result = self.insert(py, "hook", &row)?.get_item(0)?;
                let restored = PyDict::new(py);
                restored.call_method1("update", (result,))?;
                restored.set_item("target", target)?;
                Ok(restored.into_any())
            }
        }
    }
}
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<DataGovernor>()?;
    m.add("OwnershipError", m.py().get_type::<OwnershipError>())?;
    m.add("BindingError", m.py().get_type::<BindingError>())
}

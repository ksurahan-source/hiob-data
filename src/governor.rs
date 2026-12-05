use crate::POLICY;
use pyo3::{
    create_exception,
    exceptions::{PyPermissionError, PyRuntimeError, PyValueError},
    prelude::*,
    types::PyDict,
};
create_exception!(hiob_data, OwnershipError, PyPermissionError);
create_exception!(hiob_data, BindingError, PyValueError);

fn authorize_brand(planet: &str, workspace: &Bound<'_, PyAny>) -> PyResult<()> {
    authorize("brand_voice_chunk", "create", planet)?;
    if !workspace
        .extract::<String>()
        .ok()
        .is_some_and(|s| !s.trim().is_empty())
    {
        return Err(BindingError::new_err(
            "workspace_id 필수 — brand_voice_chunk 테넌티 격리 위반(cross-tenant 독 방지)",
        ));
    }
    Ok(())
}
fn tenancy_strict() -> bool {
    std::env::var("HIOB_TENANCY_STRICT")
        .is_ok_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}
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
fn nonempty(dict: Option<&Bound<'_, PyDict>>) -> bool {
    dict.is_some_and(|d| !d.is_empty())
}
impl DataGovernor {
    fn workspace_filter(
        &self,
        py: Python<'_>,
        planet: &str,
        table: &str,
        source: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        let workspace = source
            .map(|d| d.get_item("workspace_id"))
            .transpose()?
            .flatten()
            .unwrap_or_else(|| py.None().into_bound(py));
        self.assert_workspace_access(py, planet, &workspace, table)
    }
    fn update_id<'py>(
        &self,
        py: Python<'py>,
        table: &str,
        planet: &str,
        id: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if !id.is_truthy()? {
            return Err(PyValueError::new_err(format!("{table}_id 필수")));
        }
        let filters = PyDict::new(py);
        filters.set_item("id", id)?;
        self.write(
            py,
            table,
            Some("update"),
            planet,
            &fields_copy(py, fields)?,
            Some(&filters),
            None,
        )
    }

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
    fn assert_workspace_access(
        &self,
        py: Python<'_>,
        planet: &str,
        workspace_id: &Bound<'_, PyAny>,
        table: &str,
    ) -> PyResult<()> {
        let _ = planet;
        if !POLICY.tenancy_required.contains_key(table)
            && !POLICY.tenancy_strict.contains_key(table)
        {
            return Ok(());
        }
        if workspace_id
            .extract::<String>()
            .ok()
            .is_some_and(|s| !s.trim().is_empty())
        {
            return Ok(());
        }
        if tenancy_strict() || POLICY.create_only.contains_key(table) {
            return Err(BindingError::new_err(format!("[TENANCY_STRICT] {table}에 workspace_id 필수 — cross-tenant write 차단(fail-closed).")));
        }
        py.import("warnings")?.call_method1(
            "warn",
            (format!(
                "[Phase 1 준비] {table}에 workspace_id 필수(현재 경고만)"
            ),),
        )?;
        Ok(())
    }
    #[pyo3(signature=(planet,run_id,workspace_id=None,**fields))]
    fn write_reel_metric<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        run_id: &Bound<'py, PyAny>,
        workspace_id: Option<&Bound<'py, PyAny>>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("reel_metrics", "create", planet)?;
        let none = py.None().into_bound(py);
        let workspace_id = workspace_id.unwrap_or(&none);
        self.assert_workspace_access(py, planet, workspace_id, "reel_metrics")?;
        let row = fields_copy(py, fields)?;
        row.set_item("workspace_id", workspace_id)?;
        row.set_item("run_id", run_id)?;
        self.insert(py, "reel_metrics", &row)?.get_item(0)
    }
    #[pyo3(signature=(planet,workspace_id,pipa_consent,**fields))]
    fn write_capi_event<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        workspace_id: &Bound<'py, PyAny>,
        pipa_consent: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("capi_sent_events", "create", planet)?;
        if !pipa_consent.is_truthy()? {
            return Err(BindingError::new_err(
                "PIPA §17 동의 없음 — CAPI 이벤트 전송 불가(법규 위반)",
            ));
        }
        self.assert_workspace_access(py, planet, workspace_id, "capi_sent_events")?;
        let row = fields_copy(py, fields)?;
        row.set_item("pipa_consent", pipa_consent)?;
        if !workspace_id.is_none() {
            row.set_item("workspace_id", workspace_id)?;
        }
        self.insert(py, "capi_sent_events", &row)?.get_item(0)
    }
    #[pyo3(signature=(planet,rows,on_conflict="brand_slug,run_id,source,metric_date,utm_content"))]
    fn upsert_reel_metrics<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        rows: &Bound<'py, pyo3::types::PyList>,
        on_conflict: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize("reel_metrics", "create", planet)?;
        if rows.is_empty() {
            return Ok(pyo3::types::PyList::empty(py).into_any());
        }
        if tenancy_strict() {
            for row in rows.iter() {
                self.assert_workspace_access(
                    py,
                    planet,
                    &row.call_method1("get", ("workspace_id",))?,
                    "reel_metrics",
                )?;
            }
        }
        let kwargs = PyDict::new(py);
        kwargs.set_item("on_conflict", on_conflict)?;
        let data = self
            .client
            .bind(py)
            .call_method1("table", ("reel_metrics",))?
            .call_method("upsert", (rows,), Some(&kwargs))?
            .call_method0("execute")?
            .getattr("data")?;
        Ok(if data.is_truthy()? {
            data
        } else {
            rows.clone().into_any()
        })
    }
    #[pyo3(signature=(planet,workspace,source_kind,source_ref,chunk_index,text,embedding,**fields))]
    #[allow(clippy::too_many_arguments)]
    fn write_brand_voice_chunk<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        workspace: &Bound<'py, PyAny>,
        source_kind: &Bound<'py, PyAny>,
        source_ref: &Bound<'py, PyAny>,
        chunk_index: &Bound<'py, PyAny>,
        text: &str,
        embedding: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize_brand(planet, workspace)?;
        let row = fields_copy(py, fields)?;
        row.set_item("workspace", workspace)?;
        row.set_item("source_kind", source_kind)?;
        row.set_item("source_ref", source_ref)?;
        row.set_item("chunk_index", chunk_index)?;
        row.set_item("text", text.chars().take(4000).collect::<String>())?;
        row.set_item("embedding", embedding)?;
        self.insert(py, "brand_voice_chunk", &row)?.get_item(0)
    }
    fn write_brand_voice_chunks<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        workspace: &Bound<'py, PyAny>,
        rows: &Bound<'py, pyo3::types::PyList>,
    ) -> PyResult<Bound<'py, PyAny>> {
        authorize_brand(planet, workspace)?;
        let enriched = pyo3::types::PyList::empty(py);
        if rows.is_empty() {
            return Ok(enriched.into_any());
        }
        for row in rows.iter() {
            let item = row.cast::<PyDict>()?.copy()?;
            let text = item
                .get_item("text")?
                .map(|v| v.extract::<String>())
                .transpose()?
                .unwrap_or_default();
            item.set_item("text", text.chars().take(4000).collect::<String>())?;
            item.set_item("workspace", workspace)?;
            enriched.append(item)?;
        }
        let kw = PyDict::new(py);
        kw.set_item(
            "on_conflict",
            "workspace,source_kind,source_ref,chunk_index",
        )?;
        let data = self
            .client
            .bind(py)
            .call_method1("table", ("brand_voice_chunk",))?
            .call_method("upsert", (&enriched,), Some(&kw))?
            .call_method0("execute")?
            .getattr("data")?;
        Ok(if data.is_truthy()? {
            data
        } else {
            enriched.into_any()
        })
    }
    #[pyo3(signature=(planet,run_id,track,beat_index,slot_id,storage_key,*,duration_ms=None,**attrs))]
    #[allow(clippy::too_many_arguments)]
    fn write_audio<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        run_id: &Bound<'py, PyAny>,
        track: &str,
        beat_index: &Bound<'py, PyAny>,
        slot_id: &Bound<'py, PyAny>,
        storage_key: &Bound<'py, PyAny>,
        duration_ms: Option<&Bound<'py, PyAny>>,
        attrs: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if !matches!(track, "voice" | "voiceover" | "sfx" | "music") {
            return Err(PyValueError::new_err(format!("audio track 아님: {track}")));
        }
        let normalized = crate::track(track);
        if matches!(normalized, "voiceover" | "sfx") && beat_index.is_none() {
            return Err(BindingError::new_err(format!(
                "{normalized} 오디오에 beat_index 없음 (P1 음소거 위험)"
            )));
        }
        authorize("slot", "update", planet)?;
        let attributes = PyDict::new(py);
        attributes.set_item("track", normalized)?;
        attributes.set_item("beat_index", beat_index)?;
        if let Some(attrs) = attrs {
            attributes.update(attrs.as_mapping())?;
        }
        let fields = PyDict::new(py);
        fields.set_item("storage_key", storage_key)?;
        fields.set_item("duration_ms", duration_ms)?;
        fields.set_item("attributes", attributes)?;
        let artifact = self.write_artifact(py, planet, run_id, slot_id, Some(&fields))?;
        self.fill_slot(py, planet, slot_id, &artifact.get_item("id")?)?;
        Ok(artifact)
    }
    #[pyo3(signature=(table,op,planet,payload,*,r#match=None,on_conflict=None))]
    #[allow(clippy::too_many_arguments)]
    fn write<'py>(
        &self,
        py: Python<'py>,
        table: &str,
        op: Option<&str>,
        planet: &str,
        payload: &Bound<'py, PyDict>,
        r#match: Option<&Bound<'py, PyDict>>,
        on_conflict: Option<&str>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let op = op.unwrap_or("").to_lowercase();
        if !POLICY.governs(table) {
            return Err(OwnershipError::new_err(format!("'{table}'는 거버넌스 등록 테이블 아님 — generic write() 거부. SHARED/EXCLUSIVE_TABLES에 등록 후 사용(우회 방지).")));
        }
        if op == "update" && !nonempty(r#match) {
            return Err(PyValueError::new_err(
                "update는 match 필수 (예: match={\"id\": run_id}) — 무필터 전체갱신 방지",
            ));
        }
        authorize(table, POLICY.write_operation(table, &op), planet)?;
        self.workspace_filter(
            py,
            planet,
            table,
            if op == "update" {
                r#match
            } else {
                Some(payload)
            },
        )?;
        crate::query::execute_write(
            self.client.bind(py),
            table,
            &op,
            payload,
            r#match,
            on_conflict,
        )
    }
    #[pyo3(signature=(table,planet,payload,*,r#match=None,match_in=None,or_filter=None))]
    #[allow(clippy::too_many_arguments)]
    fn update_where<'py>(
        &self,
        py: Python<'py>,
        table: &str,
        planet: &str,
        payload: &Bound<'py, PyDict>,
        r#match: Option<&Bound<'py, PyDict>>,
        match_in: Option<&Bound<'py, PyDict>>,
        or_filter: Option<&str>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if !nonempty(r#match) && !nonempty(match_in) && or_filter.unwrap_or("").is_empty() {
            return Err(PyValueError::new_err(
                "update_where는 match|match_in|or_filter 필수 — 무필터 전체갱신 방지",
            ));
        }
        if !POLICY.governs(table) {
            return Err(OwnershipError::new_err(format!(
                "'{table}'는 거버넌스 등록 테이블 아님 — update_where() 거부."
            )));
        }
        authorize(table, "update", planet)?;
        self.workspace_filter(py, planet, table, r#match)?;
        let query = self
            .client
            .bind(py)
            .call_method1("table", (table,))?
            .call_method1("update", (payload,))?;
        crate::query::execute_scoped(query, r#match, match_in, None, or_filter)
    }
    #[pyo3(signature=(table,planet,*,r#match=None,match_in=None,match_lt=None))]
    fn delete<'py>(
        &self,
        py: Python<'py>,
        table: &str,
        planet: &str,
        r#match: Option<&Bound<'py, PyDict>>,
        match_in: Option<&Bound<'py, PyDict>>,
        match_lt: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if !nonempty(r#match) && !nonempty(match_in) && !nonempty(match_lt) {
            return Err(PyValueError::new_err(
                "delete는 match|match_in|match_lt 필수 — 무필터 전체삭제 방지",
            ));
        }
        if !POLICY.governs(table) {
            return Err(OwnershipError::new_err(format!(
                "'{table}'는 거버넌스 등록 테이블 아님 — delete() 거부."
            )));
        }
        if POLICY.create_only.contains_key(table) {
            authorize(table, "delete", planet)?;
        } else if !POLICY.permits(table, "update", planet) {
            authorize(table, "create", planet)?;
        }
        self.workspace_filter(py, planet, table, r#match)?;
        let query = self
            .client
            .bind(py)
            .call_method1("table", (table,))?
            .call_method0("delete")?;
        crate::query::execute_scoped(query, r#match, match_in, match_lt, None)
    }
    #[pyo3(signature=(planet,run_id,**fields))]
    fn update_run<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        run_id: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.update_id(py, "run", planet, run_id, fields)
    }
    #[pyo3(signature=(planet,clip_id,**fields))]
    fn update_clip<'py>(
        &self,
        py: Python<'py>,
        planet: &str,
        clip_id: &Bound<'py, PyAny>,
        fields: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.update_id(py, "clip", planet, clip_id, fields)
    }
}
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<DataGovernor>()?;
    m.add("OwnershipError", m.py().get_type::<OwnershipError>())?;
    m.add("BindingError", m.py().get_type::<BindingError>())
}

#[pymodule(name = "governor")]
fn governor_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    register(m)
}

use pyo3::{
    prelude::*,
    types::{PyDict, PyTuple},
};
use pythonize::{depythonize, pythonize};
use serde_json::{json, Value};

fn args<'p>(py: Python<'p>, v: &Value) -> PyResult<Bound<'p, PyTuple>> {
    let args: Vec<_> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|x| pythonize(py, x))
        .collect::<Result<_, _>>()?;
    PyTuple::new(py, args)
}
struct Harness<'p> {
    py: Python<'p>,
    governor: Bound<'p, PyAny>,
    client: Bound<'p, PyAny>,
    query: Bound<'p, PyAny>,
}
impl<'p> Harness<'p> {
    fn new(py: Python<'p>) -> PyResult<Self> {
        let mock = py.import("unittest.mock")?.getattr("Mock")?;
        let client = mock.call0()?;
        let query = mock.call0()?;
        client.getattr("table")?.setattr("return_value", &query)?;
        for key in [
            "insert", "upsert", "update", "delete", "eq", "in_", "lt", "or_",
        ] {
            query.getattr(key)?.setattr("return_value", &query)?;
        }
        let governor = py
            .import("hiob_data")?
            .getattr("DataGovernor")?
            .call1((&client,))?;
        let h = Self {
            py,
            governor,
            client,
            query,
        };
        h.response(json!([{"id":"row"}]))?;
        Ok(h)
    }
    fn response(&self, rows: Value) -> PyResult<()> {
        self.query
            .getattr("execute")?
            .getattr("return_value")?
            .setattr("data", pythonize(self.py, &rows)?)
    }
    fn call(&self, name: &str, a: Value, kw: Value) -> PyResult<Value> {
        let k = pythonize(self.py, &kw)?;
        let res = self
            .governor
            .call_method(name, args(self.py, &a)?, Some(k.cast::<PyDict>()?))?;
        Ok(depythonize(&res)?)
    }
    fn called(&self, method: &str) -> PyResult<Value> {
        Ok(depythonize(
            &self
                .query
                .getattr(method)?
                .getattr("call_args")?
                .getattr("args")?,
        )?)
    }
}
#[test]
fn governor_specialized_writes_and_ownership_failures() -> PyResult<()> {
    Python::attach(|py| {
        let h = Harness::new(py)?;
        for invalid in [json!("false"), json!("true"), json!(1), json!(null)] {
            assert!(h
                .call(
                    "write_capi_event",
                    json!(["hermes", "ws", invalid]),
                    json!({})
                )
                .is_err());
        }
        let h = Harness::new(py)?;
        for (method, a, kw, table) in [
            (
                "create_run",
                json!(["atropos",{"id":"r"}]),
                json!({}),
                "run",
            ),
            (
                "update_run_status",
                json!(["athena", "r", "ready"]),
                json!({"note":"ok"}),
                "run",
            ),
            (
                "update_run",
                json!(["metis", "r"]),
                json!({"status":"done"}),
                "run",
            ),
            (
                "create_slot",
                json!(["atropos", "r", "voice", 1]),
                json!({}),
                "slot",
            ),
            ("fill_slot", json!(["apollo", "s", "a"]), json!({}), "slot"),
            (
                "create_clip",
                json!(["atropos", "track"]),
                json!({"start_ms":0}),
                "clip",
            ),
            (
                "update_clip",
                json!(["orpheus", "clip"]),
                json!({"volume":0.5}),
                "clip",
            ),
            (
                "create_timeline",
                json!(["atropos"]),
                json!({"run_id":"r"}),
                "timeline",
            ),
            (
                "create_timeline_track",
                json!(["atropos", "tl"]),
                json!({"kind":"video"}),
                "timeline_track",
            ),
            (
                "write_hook",
                json!(["ares"]),
                json!({"text":"hook"}),
                "hook",
            ),
            (
                "write_artifact",
                json!(["janus", "run", null]),
                json!({"attributes":{"owner_planet":"wrong"}}),
                "artifact",
            ),
            (
                "write_reel_metric",
                json!(["metis", "run", "ws"]),
                json!({"ctr":0.1}),
                "reel_metrics",
            ),
            (
                "write_capi_event",
                json!(["hermes", "ws", true]),
                json!({"order_id":"o"}),
                "capi_sent_events",
            ),
            (
                "write_consent_log",
                json!(["hermes", "ws", "u", "marketing", true]),
                json!({}),
                "consent_log",
            ),
            (
                "write_meta_ad_account",
                json!(["hermes", "ws", "account", "system"]),
                json!({}),
                "meta_ad_accounts",
            ),
            (
                "write_brand_voice_chunk",
                json!(["janus", "ws", "manual", "src", 0, "text", [0.1]]),
                json!({}),
                "brand_voice_chunk",
            ),
            (
                "write_audio",
                json!(["orpheus", "run", "voice", 0, "slot", "audio.wav"]),
                json!({"duration_ms":1500}),
                "slot",
            ),
        ] {
            h.call(method, a, kw)?;
            assert_eq!(
                h.client
                    .getattr("table")?
                    .getattr("call_args")?
                    .getattr("args")?
                    .get_item(0)?
                    .extract::<String>()?,
                table,
                "{method}"
            );
        }
        let h = Harness::new(py)?;
        for (method, a, kw) in [
            ("update_clip", json!(["apollo", ""]), json!({})),
            ("update_run", json!(["metis", ""]), json!({})),
            (
                "write_audio",
                json!(["janus", "r", "sfx", 0, "s", "x"]),
                json!({}),
            ),
            (
                "write_audio",
                json!(["orpheus", "r", "sfx", null, "s", "x"]),
                json!({}),
            ),
            (
                "write_audio",
                json!(["orpheus", "r", "video", 0, "s", "x"]),
                json!({}),
            ),
            (
                "create_slot",
                json!(["atropos", "r", "sfx", null]),
                json!({}),
            ),
            (
                "write_capi_event",
                json!(["hermes", "ws", false]),
                json!({}),
            ),
            (
                "write_brand_voice_chunks",
                json!(["janus", "  ", []]),
                json!({}),
            ),
            (
                "write_consent_log",
                json!(["janus", "ws", "u", "c", true]),
                json!({}),
            ),
            (
                "write",
                json!(["unknown", "insert", "hermes", {}]),
                json!({}),
            ),
            (
                "update_where",
                json!(["unknown", "hermes", {}]),
                json!({"match":{"id":1}}),
            ),
            ("delete", json!(["capi_pre_sessions", "hermes"]), json!({})),
            (
                "delete",
                json!(["capi_pre_sessions", "janus"]),
                json!({"match":{"id":1}}),
            ),
        ] {
            assert!(h.call(method, a, kw).is_err(), "{method}");
        }
        assert_eq!(
            h.client
                .getattr("table")?
                .getattr("call_count")?
                .extract::<usize>()?,
            0
        );
        Ok(())
    })
}
#[test]
fn tenant_scopes_append_only_and_batch_payloads() -> PyResult<()> {
    Python::attach(|py| {
        let h = Harness::new(py)?;
        for table in ["ares_script_revisions", "ares_beat_plan_revisions"] {
            for (op, ws, ok) in [
                ("insert", json!("ws"), true),
                ("upsert", json!("ws"), false),
                ("insert", Value::Null, false),
            ] {
                assert_eq!(
                    h.call(
                        "write",
                        json!([table,op,"atropos",{"workspace_id":ws}]),
                        json!({})
                    )
                    .is_ok(),
                    ok
                );
            }
        }
        h.call(
            "update_where",
            json!(["clip","apollo",{"volume":1}]),
            json!({"match":{"id":"c"},"match_in":{"track":["a","b"]},"or_filter":"ready.is.null"}),
        )?;
        assert_eq!(h.called("eq")?, json!(["id", "c"]));
        assert_eq!(h.called("in_")?, json!(["track", ["a", "b"]]));
        assert_eq!(h.called("or_")?, json!(["ready.is.null"]));
        h.call(
            "delete",
            json!(["capi_pre_sessions", "hermes"]),
            json!({"match_lt":{"expires_at":"now"}}),
        )?;
        assert_eq!(h.called("lt")?, json!(["expires_at", "now"]));
        h.response(json!([]))?;
        let text = "한".repeat(4500);
        let rows = h.call(
            "write_brand_voice_chunks",
            json!(["janus","ws",[{"workspace":"other","text":text}]]),
            json!({}),
        )?;
        assert_eq!(rows[0]["workspace"], "ws");
        assert_eq!(rows[0]["text"].as_str().unwrap().chars().count(), 4000);
        assert!(h
            .call("create_timeline", json!(["atropos"]), json!({}))
            .is_err());
        assert_eq!(
            h.call(
                "upsert_reel_metrics",
                json!(["metis",[{"workspace_id":"ws"}]]),
                json!({})
            )?,
            json!([{"workspace_id":"ws"}])
        );
        Ok(())
    })
}
#[test]
fn package_exports_and_native_manifest() -> PyResult<()> {
    Python::attach(|py| {
        let m = py.import("hiob_data")?;
        for name in m.getattr("__all__")?.extract::<Vec<String>>()? {
            assert!(m.hasattr(&name)?);
        }
        let manifest = py.import("hiob_data.ownership_ssot")?;
        assert!(manifest
            .call_method0("manifest_path")?
            .call_method0("is_file")?
            .extract::<bool>()?);
        manifest.call_method0("assert_consent_log_owner_hermes")?;
        let audit = py.import("hiob_data.audit_writes")?;
        let rows = audit.call_method1("scan_source", ("db.table('run')\n  .delete()",))?;
        assert_eq!(rows.len()?, 1);
        assert_eq!(
            rows.get_item(0)?.getattr("op")?.extract::<String>()?,
            "delete"
        );
        Ok(())
    })
}

#[test]
fn old_hook_column_only_retries_once_and_restores_target() -> PyResult<()> {
    Python::attach(|py| {
        let h = Harness::new(py)?;
        let response = py.import("types")?.getattr("SimpleNamespace")?.call0()?;
        response.setattr("data", pythonize(py, &json!([{"id":"row"}]))?)?;
        let failure = pyo3::exceptions::PyRuntimeError::new_err("target column does not exist");
        let sequence = pyo3::types::PyList::empty(py);
        sequence.append(failure.value(py))?;
        sequence.append(response)?;
        h.query
            .getattr("execute")?
            .setattr("side_effect", sequence)?;
        assert_eq!(
            h.call("write_hook", json!(["ares"]), json!({"target":"swimmer"}))?,
            json!({"id":"row","target":"swimmer"})
        );
        assert_eq!(h.called("insert")?, json!([{}]));
        Ok(())
    })
}
#[test]
fn tenant_in_update_filter_and_consent_owner_are_enforced() -> PyResult<()> {
    Python::attach(|py| {
        let h = Harness::new(py)?;
        let patch = py
            .import("unittest.mock")?
            .getattr("patch")?
            .getattr("dict")?
            .call1((
                py.import("os")?.getattr("environ")?,
                pythonize(py, &json!({"HIOB_TENANCY_STRICT":"1"}))?,
            ))?;
        patch.call_method0("start")?;
        let result = (|| -> PyResult<()> {
            assert!(h
                .call(
                    "write",
                    json!(["consent_log","update","hermes",{"workspace_id":"tenant"}]),
                    json!({"match":{"id":1}})
                )
                .is_err());
            h.call(
                "write",
                json!(["consent_log", "update", "hermes", {}]),
                json!({"match":{"workspace_id":"tenant"}}),
            )?;
            assert!(h
                .call("write_capi_event", json!(["hermes", null, true]), json!({}))
                .is_err());
            assert!(h
                .call(
                    "upsert_reel_metrics",
                    json!(["metis",[{"run_id":"r"}]]),
                    json!({})
                )
                .is_err());
            Ok(())
        })();
        patch.call_method0("stop")?;
        result
    })
}

#[test]
fn ledger_foundation_forbids_service_role() {
    let policy = include_str!("../ownership_manifest.yaml");
    for rule in [
        "service_role_allowed: false",
        "per_planet_credentials: required",
    ] {
        assert!(policy.contains(rule));
    }
    if let Some(root) = std::env::var_os("HIOB_SCHEMA_ROOT") {
        let sql = std::fs::read_to_string(
            std::path::Path::new(&root)
                .join("infra/migrations/0096_planet_roles_rls_foundation.sql"),
        )
        .unwrap();
        for required in [
            "NOBYPASSRLS",
            "db_ownership_ledger",
            "service_role_allowed",
            "hiob_planet_",
            "janus",
            "ares",
            "athena",
            "orpheus",
            "apollo",
            "parzifal",
            "karma",
            "hermes",
            "metis",
            "atropos",
            "artemis",
            "hephaestus",
        ] {
            assert!(sql.contains(required), "{required}");
        }
    }
}

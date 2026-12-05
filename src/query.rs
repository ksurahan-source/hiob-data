use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use pyo3::PyTypeInfo;

#[pyfunction(signature=(client, table, op, payload, *, filters=None, on_conflict=None))]
pub fn execute_write<'py>(
    client: &Bound<'py, PyAny>,
    table: &str,
    op: &str,
    payload: &Bound<'py, PyDict>,
    filters: Option<&Bound<'py, PyDict>>,
    on_conflict: Option<&str>,
) -> PyResult<Bound<'py, PyAny>> {
    let query = client.call_method1("table", (table,))?;
    let query = match op {
        "insert" => query.call_method1("insert", (payload,))?,
        "upsert" => {
            let keywords = PyDict::new(client.py());
            if let Some(columns) = on_conflict.filter(|columns| !columns.is_empty()) {
                keywords.set_item("on_conflict", columns)?;
            }
            query.call_method("upsert", (payload,), Some(&keywords))?
        }
        "update" => {
            let mut update = query.call_method1("update", (payload,))?;
            if let Some(filters) = filters {
                for (column, value) in filters.iter() {
                    update = update.call_method1("eq", (column, value))?;
                }
            }
            update
        }
        _ => {
            return Err(PyValueError::new_err(format!(
                "알 수 없는 op: {op} (insert|update|upsert)"
            )))
        }
    };
    query.call_method0("execute")?.getattr("data")
}

#[pyfunction(signature=(query, *, filters=None, match_in=None, match_lt=None, or_filter=None))]
pub fn execute_scoped<'py>(
    mut query: Bound<'py, PyAny>,
    filters: Option<&Bound<'py, PyDict>>,
    match_in: Option<&Bound<'py, PyDict>>,
    match_lt: Option<&Bound<'py, PyDict>>,
    or_filter: Option<&str>,
) -> PyResult<Bound<'py, PyAny>> {
    for (method, values) in [("eq", filters), ("in_", match_in), ("lt", match_lt)] {
        if let Some(values) = values {
            for (column, value) in values.iter() {
                let value = if method == "in_" && !value.is_instance_of::<pyo3::types::PyList>() {
                    pyo3::types::PyList::type_object(query.py()).call1((value,))?
                } else {
                    value
                };
                query = query.call_method1(method, (column, value))?;
            }
        }
    }
    if let Some(expr) = or_filter.filter(|expr| !expr.is_empty()) {
        query = query.call_method1("or_", (expr,))?;
    }
    query.call_method0("execute")?.getattr("data")
}

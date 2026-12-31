// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

//! Minimal JSON and C ABI for direct KNXnet/IP and offline demonstrations.

#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, OnceLock};

use devknx::ets::{EtsGroup, parse_group_address};
use devknx::operations::{OperationRequest, prepare};
use serde_json::{Value, json};

mod direct;

mod interface {
    /// The fields consumed by the shared demo model and returned to Swift.
    #[derive(Clone, Debug)]
    pub struct DisplayCapture {
        pub id: Option<i64>,
        pub timestamp_ms: u64,
        pub direction: String,
        pub source: String,
        pub destination: String,
        pub service: String,
        pub label: Option<String>,
        pub dpts: Vec<String>,
        pub value: Option<String>,
        pub raw_cemi: String,
    }
}

#[allow(dead_code)]
#[path = "../../../src/demo.rs"]
mod demo;

static DEMO: OnceLock<Mutex<Option<demo::DemoModel>>> = OnceLock::new();

fn demo_state() -> &'static Mutex<Option<demo::DemoModel>> {
    DEMO.get_or_init(|| Mutex::new(None))
}

fn required_string<'a>(request: &'a Value, field: &str) -> Result<&'a str, String> {
    request
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing or invalid {field}"))
}

fn poll_response(model: &demo::DemoModel, after: i64) -> Value {
    let rows = model
        .rows()
        .iter()
        .filter(|row| row.id.is_some_and(|id| id > after))
        .map(|row| {
            json!({
                "id": row.id.unwrap_or_default(),
                "observed_at_ms": i64::try_from(row.timestamp_ms).unwrap_or(i64::MAX),
                "source": row.source,
                "destination": row.destination,
                "service": row.service,
                "direction": row.direction,
                "raw_cemi": row.raw_cemi,
                "enrichment": {
                    "group_name": row.label,
                    "value": row.value,
                    "dpts": row.dpts,
                },
            })
        })
        .collect::<Vec<_>>();
    let groups = model
        .groups()
        .iter()
        .map(|group| {
            json!({
                "address": group.address,
                "name": group.name,
                "value": group.value,
                "dpt": group.dpt,
            })
        })
        .collect::<Vec<_>>();
    json!({ "state": "demo", "rows": rows, "groups": groups })
}

fn frame_for(
    model: &demo::DemoModel,
    address: &str,
    dpt: &str,
    value: &str,
) -> Result<String, String> {
    let group = model
        .groups()
        .iter()
        .find(|group| group.address == address)
        .ok_or_else(|| format!("No demo group object exists at {address}"))?;
    let address_raw = parse_group_address(&group.address)
        .map_err(|error| error.to_string())?
        .raw();
    let metadata = EtsGroup {
        address_raw,
        notation: group.address.clone(),
        name: group.name.clone(),
        description: String::new(),
        hierarchy: Vec::new(),
        dpts: vec![group.dpt.clone()],
    };
    let prepared = prepare(
        OperationRequest::TypedWrite {
            address_raw,
            dpt: if dpt.trim().is_empty() {
                None
            } else {
                Some(dpt.trim().to_owned())
            },
            value: value.to_owned(),
        },
        Some(&metadata),
    )
    .map_err(|error| error.to_string())?;
    Ok(encode_hex(prepared.frame.as_bytes()))
}

fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        output.push(char::from(DIGITS[usize::from(*byte >> 4)]));
        output.push(char::from(DIGITS[usize::from(*byte & 0x0f)]));
    }
    output
}

fn handle_request(request: Value) -> Result<Value, String> {
    let operation = required_string(&request, "op")?;
    if operation == "discover"
        || (operation == "open" && request.get("endpoint").is_some())
        || request["session"]
            .as_str()
            .is_some_and(|s| s.starts_with("direct-"))
    {
        return direct::handle(operation, &request);
    }
    match operation {
        "open" => {
            let demo_flag = request
                .get("demo")
                .map(|value| value.as_str() == Some("1") || value.as_i64() == Some(1))
                .unwrap_or(false);
            if !demo_flag {
                return Err("enter a KNX gateway address".to_owned());
            }
            let mut state = demo_state()
                .lock()
                .map_err(|_| "demo state is unavailable".to_owned())?;
            *state = Some(demo::DemoModel::new());
            Ok(json!({ "session": "demo" }))
        }
        "poll" => {
            if required_string(&request, "session")? != "demo" {
                return Err("unknown demo session".to_owned());
            }
            let after = required_string(&request, "after")?
                .parse::<i64>()
                .map_err(|_| "after must be an integer ID string".to_owned())?;
            let mut state = demo_state()
                .lock()
                .map_err(|_| "demo state is unavailable".to_owned())?;
            let model = state
                .as_mut()
                .ok_or_else(|| "demo session is not open".to_owned())?;
            model.tick();
            Ok(poll_response(model, after))
        }
        "read" => {
            if required_string(&request, "session")? != "demo" {
                return Err("unknown demo session".to_owned());
            }
            let address = required_string(&request, "address")?;
            let mut state = demo_state()
                .lock()
                .map_err(|_| "demo state is unavailable".to_owned())?;
            let model = state
                .as_mut()
                .ok_or_else(|| "demo session is not open".to_owned())?;
            let value = model.read(address)?;
            Ok(json!({ "address": address, "value": value }))
        }
        "preview" | "write" => {
            if required_string(&request, "session")? != "demo" {
                return Err("unknown demo session".to_owned());
            }
            let address = required_string(&request, "address")?;
            let dpt = required_string(&request, "dpt")?;
            let value = required_string(&request, "value")?;
            let mut state = demo_state()
                .lock()
                .map_err(|_| "demo state is unavailable".to_owned())?;
            let model = state
                .as_mut()
                .ok_or_else(|| "demo session is not open".to_owned())?;
            let frame = frame_for(model, address, dpt, value)?;
            if operation == "preview" {
                return Ok(json!({ "frame": frame }));
            }

            let confirmed_frame = required_string(&request, "frame")?;
            if confirmed_frame != frame {
                return Err("frame does not match the current write preview".to_owned());
            }
            model.write(address, dpt, value)?;
            Ok(json!({ "frame": frame }))
        }
        "close" => {
            if required_string(&request, "session")? != "demo" {
                return Err("unknown demo session".to_owned());
            }
            let mut state = demo_state()
                .lock()
                .map_err(|_| "demo state is unavailable".to_owned())?;
            *state = None;
            Ok(json!({ "closed": true }))
        }
        _ => Err(format!("unsupported operation: {operation}")),
    }
}

fn json_response(input: &str) -> String {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let request = serde_json::from_str::<Value>(input)
            .map_err(|error| format!("invalid JSON request: {error}"))?;
        handle_request(request)
    }));
    match result {
        Ok(Ok(response)) => response.to_string(),
        Ok(Err(error)) => json!({ "error": error }).to_string(),
        Err(_) => json!({ "error": "internal monitor error" }).to_string(),
    }
}

fn string_into_raw(value: String) -> *mut c_char {
    CString::new(value)
        .unwrap_or_else(|_| {
            CString::new("{\"error\":\"invalid response string\"}").expect("static JSON has no NUL")
        })
        .into_raw()
}

/// Process one JSON request and return a JSON response owned by Rust.
///
/// # Safety
/// `input` must be null or point to a readable, NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn monitor_request(input: *const c_char) -> *mut c_char {
    if input.is_null() {
        return string_into_raw(json!({ "error": "request is null" }).to_string());
    }
    let response = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller guarantees a readable NUL-terminated C string.
        let bytes = unsafe { CStr::from_ptr(input) }.to_bytes();
        let text =
            std::str::from_utf8(bytes).map_err(|_| "request is not valid UTF-8".to_owned())?;
        Ok::<_, String>(json_response(text))
    }));
    match response {
        Ok(Ok(value)) => string_into_raw(value),
        Ok(Err(error)) => string_into_raw(json!({ "error": error }).to_string()),
        Err(_) => string_into_raw(json!({ "error": "internal monitor error" }).to_string()),
    }
}

/// Release a string previously returned by [`monitor_request`].
///
/// # Safety
/// `output` must be null or a pointer previously returned by `monitor_request`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn monitor_free(output: *mut c_char) {
    if !output.is_null() {
        // SAFETY: the caller promises this pointer came from `monitor_request`.
        drop(unsafe { CString::from_raw(output) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_demo_supports_poll_read_preview_and_confirmed_write() {
        let opened = handle_request(json!({ "op": "open", "demo": "1" })).unwrap();
        assert_eq!(opened["session"], "demo");

        let polled =
            handle_request(json!({ "op": "poll", "session": "demo", "after": "0" })).unwrap();
        assert_eq!(polled["state"], "demo");
        assert_eq!(polled["rows"].as_array().unwrap().len(), 5);
        assert_eq!(polled["groups"].as_array().unwrap().len(), 5);
        assert_eq!(
            polled["rows"][0]["enrichment"]["group_name"],
            "Living room ceiling"
        );

        let read =
            handle_request(json!({ "op": "read", "session": "demo", "address": "1/0/1" })).unwrap();
        assert_eq!(read["value"], "false");

        let preview = handle_request(json!({
            "op": "preview", "session": "demo", "address": "1/0/1", "dpt": "DPT-1-1", "value": "true"
        })).unwrap();
        let frame = preview["frame"].as_str().unwrap();
        let write = handle_request(json!({
            "op": "write", "session": "demo", "address": "1/0/1", "dpt": "DPT-1-1", "value": "true", "frame": frame
        })).unwrap();
        assert_eq!(write["frame"], frame);
    }
}

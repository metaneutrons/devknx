// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

//! JSON bridge used by the macOS native application.
//!
//! The bridge intentionally keeps session ownership in this process. Closing a
//! bridge session drops its viewer and follower, while `disconnect` explicitly
//! asks the shared daemon to end the KNX connection.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use devknx::enrichment::{enrich_capture, enrich_response_frame, raw_group_value};
use devknx::ets::{CsvEncoding, EtsFormat, EtsGroup, parse_dpt, parse_group_address};
use devknx::ipc::{IpcMessage, ReadOutcome, WireState};
use devknx::operations::{OperationRequest, prepare};
use devknx::service::LiveCapture;
use devknx::storage::CaptureStore;
use knx_rs_core::address::GroupAddress;
use serde_json::{Value, json};

use crate::demo::{DemoGroup, DemoModel};
use crate::ets_import::{self, EtsImportPreview};
use crate::history;
use crate::interface::{self, Follower};
use crate::remote::Remote;

const PAGE_SIZE: u32 = 1_000;
const SEARCH_PAGE_SIZE: u32 = 256;
const SEARCH_RESULT_LIMIT: usize = 200;

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
type SessionHandle = Arc<Mutex<BridgeSession>>;
type SessionMap = HashMap<String, SessionHandle>;
static SESSIONS: OnceLock<Mutex<SessionMap>> = OnceLock::new();

struct BridgeSession {
    kind: SessionKind,
    pending_write: Option<PendingWrite>,
    pending_import: Option<(String, EtsImportPreview)>,
}

enum SessionKind {
    Demo(DemoModel),
    Local(LocalSession),
    Offline { database: PathBuf },
    Remote(Remote),
}

struct LocalSession {
    database: PathBuf,
    endpoint: String,
    follower: Follower,
    state: &'static str,
    detail: String,
    gap: bool,
    disconnected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingWrite {
    address_raw: u16,
    dpt: String,
    value: String,
    frame: String,
}

/// Handle one JSON request from the macOS application and return one JSON object.
///
/// Every input object property must be a string. Invalid requests are returned
/// as `{ "error": "..." }` so the Swift side can use one response contract.
pub fn request(input: &str) -> String {
    let result = parse_fields(input).and_then(|fields| dispatch(&fields));
    match result {
        Ok(value) => serde_json::to_string(&value)
            .unwrap_or_else(|_| "{\"error\":\"could not encode response\"}".into()),
        Err(error) => serde_json::to_string(&json!({"error": error}))
            .unwrap_or_else(|_| "{\"error\":\"request failed\"}".into()),
    }
}

fn parse_fields(input: &str) -> Result<HashMap<String, String>, String> {
    let value: Value = serde_json::from_str(input).map_err(|error| error.to_string())?;
    let object = value
        .as_object()
        .ok_or_else(|| "request must be a JSON object".to_owned())?;
    object
        .iter()
        .map(|(key, value)| {
            value
                .as_str()
                .map(|value| (key.clone(), value.to_owned()))
                .ok_or_else(|| format!("request field {key} must be a string"))
        })
        .collect()
}

fn dispatch(fields: &HashMap<String, String>) -> Result<Value, String> {
    match required(fields, "op")? {
        "discover" => discover(),
        "open" => open_session(fields),
        "poll" => poll_session(fields),
        "search" => search_session(fields, false),
        "sent" => search_session(fields, true),
        "read" => read_group(fields),
        "preview" => preview_write(fields),
        "write" => write_group(fields),
        "disconnect" => connection_action(fields, false),
        "reconnect" => connection_action(fields, true),
        "close" => close_session(fields),
        "export" => export_capture(fields),
        "importPreview" => import_preview(fields),
        "import" => import_capture(fields),
        "rest" => rest_action(fields),
        "daemon" => daemon_action(fields),
        "project" | "older" | "counts" | "erase" => capture_action(fields),
        operation => Err(format!("unknown operation: {operation}")),
    }
}

fn discover() -> Result<Value, String> {
    let mut gateways = interface::discover_gateways()?;
    gateways.sort_by_key(|gateway| gateway.address);
    gateways.dedup_by_key(|gateway| gateway.address);
    Ok(json!({
        "gateways": gateways.into_iter().map(|gateway| json!({
            "name": gateway.name,
            "address": gateway.address.ip().to_string(),
            "port": gateway.address.port().to_string(),
            "individual": knx_rs_core::address::IndividualAddress::from_raw(gateway.individual_address).to_string(),
        })).collect::<Vec<_>>(),
    }))
}

fn open_session(fields: &HashMap<String, String>) -> Result<Value, String> {
    let demo = fields.get("demo").is_some_and(|value| value == "1");
    let offline = fields.get("offline").is_some_and(|value| value == "1");
    if demo && (offline || fields.contains_key("endpoint") || fields.contains_key("host")) {
        return Err("demo cannot be combined with endpoint, host, or offline".into());
    }
    if offline && (fields.contains_key("endpoint") || fields.contains_key("host")) {
        return Err("offline cannot be combined with endpoint or host".into());
    }

    let kind = if demo {
        SessionKind::Demo(DemoModel::new())
    } else if let Some(host) = fields.get("host") {
        if offline {
            return Err("offline cannot be combined with a remote host".into());
        }
        let endpoint = canonical_endpoint(required(fields, "endpoint")?)?;
        SessionKind::Remote(Remote::open(host, &endpoint)?)
    } else if offline {
        let database = PathBuf::from(required(fields, "database")?);
        drop(CaptureStore::open_existing(&database).map_err(|error| error.to_string())?);
        SessionKind::Offline { database }
    } else {
        let endpoint = canonical_endpoint(required(fields, "endpoint")?)?;
        let database = fields.get("database").map_or_else(
            || devknx::paths::database_for_endpoint(&endpoint),
            |database| Ok(PathBuf::from(database)),
        )?;
        interface::ensure_database(&database)?;
        interface::connect_owner(&database, &endpoint)?;
        let follower = Follower::start(database.clone());
        SessionKind::Local(LocalSession {
            database,
            endpoint,
            follower,
            state: "retrying",
            detail: "Waiting for the capture owner".into(),
            gap: false,
            disconnected: false,
        })
    };

    let id = format!(
        "apple-{}-{}",
        std::process::id(),
        NEXT_SESSION.fetch_add(1, Ordering::Relaxed)
    );
    let session = BridgeSession {
        kind,
        pending_write: None,
        pending_import: None,
    };
    registry()?.insert(id.clone(), Arc::new(Mutex::new(session)));
    Ok(json!({"session": id}))
}

fn canonical_endpoint(endpoint: &str) -> Result<String, String> {
    let normalized = endpoint
        .strip_prefix("routing://")
        .map_or_else(|| endpoint.to_owned(), |tail| format!("router://{tail}"));
    devknx::paths::canonical_endpoint(&normalized)
}

fn poll_session(fields: &HashMap<String, String>) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let after = fields.get("after").map_or(Ok(0_i64), |value| {
        value
            .parse::<i64>()
            .map_err(|_| "after must be a nonnegative event ID".to_owned())
    })?;
    if after < 0 {
        return Err("after must be a nonnegative event ID".into());
    }
    let handle = session_handle(id)?;
    let mut session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;

    let mut invalidate_preview = false;
    let response = match &mut session.kind {
        SessionKind::Demo(model) => {
            model.tick();
            let rows = model
                .rows()
                .iter()
                .filter(|row| row.id.is_some_and(|row_id| row_id > after))
                .map(display_capture_json)
                .collect::<Vec<_>>();
            json!({
                "state": "demo",
                "detail": "Offline demonstration",
                "gap": false,
                "rows": rows,
                "groups": model.groups().iter().map(demo_group_json).collect::<Vec<_>>(),
            })
        }
        SessionKind::Offline { database } => {
            let rows = read_capture_rows(database, after)?;
            json!({
                "state": "offline",
                "detail": "Viewing the saved capture",
                "gap": false,
                "rows": rows,
            })
        }
        SessionKind::Local(local) => {
            let mut lost_preview = false;
            if !local.disconnected {
                for event in local.follower.receiver.try_iter().take(500) {
                    match event {
                        Ok(IpcMessage::State { value, .. }) => {
                            let (state, detail) = state_detail(&value);
                            lost_preview |= state != "connected";
                            local.state = state;
                            local.detail = detail;
                        }
                        Ok(IpcMessage::Lagged { count, .. }) => {
                            local.gap = true;
                            local.detail = format!("Local capture stream missed {count} events");
                            lost_preview = true;
                        }
                        Ok(_) => {}
                        Err(error) => {
                            local.gap = true;
                            local.state = "retrying";
                            local.detail = format!("Capture owner unavailable: {error}");
                            lost_preview = true;
                        }
                    }
                }
            }
            if lost_preview {
                invalidate_preview = true;
            }
            let rows = read_capture_rows(&local.database, after)?;
            json!({
                "state": local.state,
                "detail": local.detail,
                "gap": local.gap,
                "rows": rows,
            })
        }
        SessionKind::Remote(remote) => {
            remote.poll();
            let status = remote_state(remote);
            if status.0 != "connected" {
                invalidate_preview = true;
            }
            json!({
                "state": status.0,
                "detail": remote.status,
                "gap": remote.gap,
                "rows": remote.rows.iter()
                    .filter(|row| row.id.is_some_and(|row_id| row_id > after))
                    .map(display_capture_json)
                    .collect::<Vec<_>>(),
            })
        }
    };
    if invalidate_preview {
        session.pending_write = None;
    }
    drop(session);
    Ok(response)
}

fn state_detail(state: &WireState) -> (&'static str, String) {
    match state {
        WireState::Connected { endpoint } => ("connected", endpoint.clone()),
        WireState::WaitingRetry { reason, delay_ms } => (
            "retrying",
            format!("{reason} · retry in {} s", delay_ms.div_ceil(1_000)),
        ),
        WireState::Idle => ("retrying", "Waiting for a connection attempt".into()),
        WireState::Connecting { attempt } => {
            ("retrying", format!("Connecting · attempt {attempt}"))
        }
        WireState::Stopped => ("offline", "Capture session stopped".into()),
        WireState::StorageFailed { reason } => {
            ("offline", format!("Capture storage failed: {reason}"))
        }
    }
}

fn remote_state(remote: &Remote) -> (&'static str, String) {
    let status = remote.status.to_ascii_lowercase();
    if status.starts_with("live ·") || status.starts_with("connected") {
        ("connected", remote.status.clone())
    } else if status.contains("connect") || status.contains("retry") {
        ("retrying", remote.status.clone())
    } else {
        ("offline", remote.status.clone())
    }
}

fn read_capture_rows(database: &Path, after: i64) -> Result<Vec<Value>, String> {
    let store = CaptureStore::open_existing(database).map_err(|error| error.to_string())?;
    let captures = if after == 0 {
        store.read_latest(nonzero(PAGE_SIZE))
    } else {
        store.read_after(after, nonzero(PAGE_SIZE))
    }
    .map_err(|error| error.to_string())?;
    display_stored(&store, captures)
}

fn display_stored(
    store: &CaptureStore,
    captures: Vec<devknx::storage::StoredCapture>,
) -> Result<Vec<Value>, String> {
    captures
        .into_iter()
        .map(|capture| {
            let message = IpcMessage::from(&LiveCapture {
                id: Some(capture.id),
                event: capture.event,
            });
            let enrichment = enrich_capture(&message, store).map_err(|error| error.to_string())?;
            let row = history::display(message, enrichment)
                .ok_or_else(|| "capture row could not be decoded".to_owned())?;
            Ok(display_capture_json(&row))
        })
        .collect()
}

fn display_capture_json(row: &crate::interface::DisplayCapture) -> Value {
    json!({
        "id": row.id,
        "observed_at_ms": row.timestamp_ms,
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
}

fn demo_group_json(group: &DemoGroup) -> Value {
    json!({
        "address": group.address,
        "name": group.name,
        "value": group.value,
        "dpt": group.dpt,
    })
}

fn search_session(fields: &HashMap<String, String>, sent: bool) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let query = fields.get("query").map_or("", String::as_str);
    let handle = session_handle(id)?;
    let session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    let rows = match &session.kind {
        SessionKind::Demo(model) => model
            .rows()
            .iter()
            .rev()
            .filter(|row| !sent || (row.direction == "sent" && row.service == "Write"))
            .filter(|row| row.matches(query))
            .take(SEARCH_RESULT_LIMIT)
            .map(display_capture_json)
            .collect(),
        SessionKind::Remote(remote) => remote
            .rows
            .iter()
            .rev()
            .filter(|row| !sent || (row.direction == "sent" && row.service == "Write"))
            .filter(|row| row.matches(query))
            .take(SEARCH_RESULT_LIMIT)
            .map(display_capture_json)
            .collect(),
        SessionKind::Offline { database } => search_database(database, query, sent)?,
        SessionKind::Local(local) => search_database(&local.database, query, sent)?,
    };
    drop(session);
    Ok(json!({"rows": rows}))
}

fn search_database(database: &Path, query: &str, sent: bool) -> Result<Vec<Value>, String> {
    let store = CaptureStore::open_existing(database).map_err(|error| error.to_string())?;
    let mut before = i64::MAX;
    let mut results = Vec::new();
    while results.len() < SEARCH_RESULT_LIMIT {
        if sent {
            let batch = store
                .sent_before(before, nonzero(SEARCH_PAGE_SIZE))
                .map_err(|error| error.to_string())?;
            if batch.is_empty() {
                break;
            }
            for item in batch {
                before = item.id;
                let address = GroupAddress::from_raw(item.address_raw);
                let dpts: Vec<String> = item.dpt.into_iter().collect();
                let value = dpts.first().and_then(|dpt_token| {
                    let payload = raw_group_value(&item.raw_cemi)?;
                    parse_dpt(dpt_token)
                        .ok()
                        .and_then(|dpt| knx_rs_core::dpt::decode(dpt, &payload).ok())
                        .map(|value| value.to_string())
                });
                let row = crate::interface::DisplayCapture {
                    id: Some(item.id),
                    timestamp_ms: u64::try_from(item.started_at_ms).unwrap_or_default(),
                    direction: "Sent".into(),
                    source: item.origin,
                    destination: address.to_string(),
                    service: "Write".into(),
                    label: store
                        .ets_group(address)
                        .map_err(|error| error.to_string())?
                        .map(|group| group.name),
                    dpts,
                    value,
                    raw_cemi: item.raw_cemi,
                };
                if row.matches(query) {
                    results.push(display_capture_json(&row));
                    if results.len() == SEARCH_RESULT_LIMIT {
                        break;
                    }
                }
            }
        } else {
            let batch = store
                .read_before(before, nonzero(SEARCH_PAGE_SIZE))
                .map_err(|error| error.to_string())?;
            if batch.is_empty() {
                break;
            }
            for capture in batch.into_iter().rev() {
                before = capture.id;
                let message = IpcMessage::from(&LiveCapture {
                    id: Some(capture.id),
                    event: capture.event,
                });
                let enrichment =
                    enrich_capture(&message, &store).map_err(|error| error.to_string())?;
                let row = history::display(message, enrichment)
                    .ok_or_else(|| "capture row could not be decoded".to_owned())?;
                if row.matches(query) {
                    results.push(display_capture_json(&row));
                    if results.len() == SEARCH_RESULT_LIMIT {
                        break;
                    }
                }
            }
        }
    }
    Ok(results)
}

fn read_group(fields: &HashMap<String, String>) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let address = required(fields, "address")?;
    let handle = session_handle(id)?;
    let mut session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    let response = match &mut session.kind {
        SessionKind::Demo(model) => Ok(json!({"value": model.read(address)?})),
        SessionKind::Local(local) => {
            let request = interface::read_request(address)?;
            match interface::operate(&local.database, &request)? {
                IpcMessage::OperationResult { read, .. } => match read {
                    Some(ReadOutcome::Response { raw_cemi }) => {
                        let store = CaptureStore::open_existing(&local.database)
                            .map_err(|error| error.to_string())?;
                        let enrichment = enrich_response_frame(&raw_cemi, &store)
                            .map_err(|error| error.to_string())?;
                        Ok(json!({
                            "value": enrichment.and_then(|entry| entry.value),
                            "frame": raw_cemi,
                        }))
                    }
                    Some(ReadOutcome::NoResponse) | None => {
                        Ok(json!({"value": null, "frame": null}))
                    }
                },
                IpcMessage::OperationError { reason } => Err(reason),
                _ => Err("capture owner returned an unexpected read result".into()),
            }
        }
        SessionKind::Offline { .. } => Err("read requires a live connection".into()),
        SessionKind::Remote(_) => Err("remote SSH sessions are read-only".into()),
    };
    drop(session);
    response
}

fn preview_write(fields: &HashMap<String, String>) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let address = required(fields, "address")?;
    let dpt = fields.get("dpt").map_or("", String::as_str).trim();
    let value = required(fields, "value")?;
    let address_raw = parse_group_address(address)
        .map_err(|error| error.to_string())?
        .raw();
    let handle = session_handle(id)?;
    let mut session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    let frame = match &session.kind {
        SessionKind::Demo(model) => prepare_for_demo(model, address, dpt, value)?,
        SessionKind::Local(local) if local.state == "connected" && !local.disconnected => {
            prepare_for_capture(&local.database, address, dpt, value)?
        }
        SessionKind::Local(_) => return Err("connect before preparing a write".into()),
        SessionKind::Offline { .. } => return Err("offline captures are read-only".into()),
        SessionKind::Remote(_) => return Err("remote SSH sessions are read-only".into()),
    };
    session.pending_write = Some(PendingWrite {
        address_raw,
        dpt: dpt.to_owned(),
        value: value.to_owned(),
        frame: frame.clone(),
    });
    drop(session);
    Ok(json!({"frame": frame}))
}

fn write_group(fields: &HashMap<String, String>) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let address = required(fields, "address")?;
    let dpt = fields.get("dpt").map_or("", String::as_str).trim();
    let value = required(fields, "value")?;
    let frame = required(fields, "frame")?;
    let address_raw = parse_group_address(address)
        .map_err(|error| error.to_string())?
        .raw();
    let handle = session_handle(id)?;
    let mut session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    let pending = session
        .pending_write
        .as_ref()
        .ok_or_else(|| "prepare a fresh write preview first".to_owned())?;
    if pending.address_raw != address_raw
        || pending.dpt != dpt
        || pending.value != value
        || pending.frame != frame
    {
        return Err("write does not match the latest preview; prepare again".into());
    }

    let current_frame = match &session.kind {
        SessionKind::Demo(model) => prepare_for_demo(model, address, dpt, value)?,
        SessionKind::Local(local) if local.state == "connected" && !local.disconnected => {
            prepare_for_capture(&local.database, address, dpt, value)?
        }
        SessionKind::Local(_) => return Err("connection changed; prepare a new preview".into()),
        SessionKind::Offline { .. } => return Err("offline captures are read-only".into()),
        SessionKind::Remote(_) => return Err("remote SSH sessions are read-only".into()),
    };
    if current_frame != frame {
        session.pending_write = None;
        return Err("ETS metadata or encoded frame changed; prepare a new preview".into());
    }

    // Consume first so a transport error cannot accidentally replay the write.
    session.pending_write = None;
    let response = match &mut session.kind {
        SessionKind::Demo(model) => {
            model.write(address, dpt, value)?;
            Ok(json!({"frame": frame}))
        }
        SessionKind::Local(local) => {
            let request = interface::write_request(address, dpt, value)?;
            match interface::operate(&local.database, &request)? {
                IpcMessage::OperationResult {
                    audit_id,
                    capture_id,
                    raw_cemi,
                    ..
                } => Ok(json!({
                    "audit_id": audit_id,
                    "capture_id": capture_id,
                    "frame": raw_cemi,
                })),
                IpcMessage::OperationError { reason } => Err(reason),
                _ => Err("capture owner returned an unexpected write result".into()),
            }
        }
        SessionKind::Offline { .. } | SessionKind::Remote(_) => Err("session is read-only".into()),
    };
    drop(session);
    response
}

fn prepare_for_capture(
    database: &Path,
    address: &str,
    dpt: &str,
    value: &str,
) -> Result<String, String> {
    let address = parse_group_address(address).map_err(|error| error.to_string())?;
    let store = CaptureStore::open_existing(database).map_err(|error| error.to_string())?;
    let group = store
        .ets_group(address)
        .map_err(|error| error.to_string())?;
    let request = OperationRequest::TypedWrite {
        address_raw: address.raw(),
        dpt: (!dpt.is_empty()).then(|| dpt.to_owned()),
        value: value.to_owned(),
    };
    let prepared = prepare(request, group.as_ref()).map_err(|error| error.to_string())?;
    Ok(hex(prepared.frame.as_bytes()))
}

fn prepare_for_demo(
    model: &DemoModel,
    address: &str,
    dpt: &str,
    value: &str,
) -> Result<String, String> {
    let requested = parse_group_address(address).map_err(|error| error.to_string())?;
    let group = model
        .groups()
        .iter()
        .find(|group| parse_group_address(&group.address).is_ok_and(|parsed| parsed == requested))
        .ok_or_else(|| format!("No demo group object exists at {address}"))?;
    let request = OperationRequest::TypedWrite {
        address_raw: requested.raw(),
        dpt: (!dpt.is_empty()).then(|| dpt.to_owned()),
        value: value.to_owned(),
    };
    let ets_group = demo_ets_group(group)?;
    let prepared = prepare(request, Some(&ets_group)).map_err(|error| error.to_string())?;
    Ok(hex(prepared.frame.as_bytes()))
}

fn demo_ets_group(group: &DemoGroup) -> Result<EtsGroup, String> {
    let address_raw = parse_group_address(&group.address)
        .map_err(|error| error.to_string())?
        .raw();
    Ok(EtsGroup {
        address_raw,
        notation: group.address.clone(),
        name: group.name.clone(),
        description: String::new(),
        hierarchy: Vec::new(),
        dpts: vec![group.dpt.clone()],
    })
}

fn connection_action(fields: &HashMap<String, String>, reconnect: bool) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let handle = session_handle(id)?;
    let mut session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    session.pending_write = None;
    session.pending_import = None;
    let response = match &mut session.kind {
        SessionKind::Local(local) if reconnect => {
            interface::connect_owner(&local.database, &local.endpoint)?;
            local.disconnected = false;
            local.state = "retrying";
            local.detail = "Reconnecting to the capture owner".into();
            Ok(json!({"state": local.state, "detail": local.detail}))
        }
        SessionKind::Local(local) => {
            let detail = interface::disconnect_owner(&local.database)?;
            local.disconnected = true;
            local.state = "offline";
            local.detail = detail;
            Ok(json!({"state": local.state, "detail": local.detail}))
        }
        SessionKind::Remote(remote) if reconnect => {
            remote.reconnect();
            Ok(json!({"state": remote_state(remote).0, "detail": remote.status}))
        }
        SessionKind::Remote(_) => {
            Err("remote sessions are read-only; close the viewer to end SSH".into())
        }
        SessionKind::Demo(_) => Err("demo sessions do not have a live connection".into()),
        SessionKind::Offline { .. } => Err("offline sessions do not have a live connection".into()),
    };
    drop(session);
    response
}

fn close_session(fields: &HashMap<String, String>) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let removed = registry()?.remove(id);
    if removed.is_none() {
        return Err("unknown session".into());
    }
    Ok(json!({"closed": true}))
}

fn export_capture(fields: &HashMap<String, String>) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let path = PathBuf::from(required(fields, "path")?);
    let handle = session_handle(id)?;
    let session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    let database = match &session.kind {
        SessionKind::Local(local) => local.database.clone(),
        SessionKind::Offline { database } => database.clone(),
        SessionKind::Demo(_) => return Err("demo history cannot be exported as a capture".into()),
        SessionKind::Remote(_) => return Err("remote SSH history cannot be exported".into()),
    };
    drop(session);
    let count = interface::export_csv(&database, &path)?;
    Ok(json!({"count": count, "path": path.to_string_lossy()}))
}

fn import_preview(fields: &HashMap<String, String>) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let path = PathBuf::from(required(fields, "path")?);
    let handle = session_handle(id)?;
    let session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    let database = match &session.kind {
        SessionKind::Local(local) => local.database.clone(),
        SessionKind::Offline { database } => database.clone(),
        SessionKind::Demo(_) => return Err("ETS import needs a capture database".into()),
        SessionKind::Remote(_) => return Err("remote SSH sessions are read-only".into()),
    };
    drop(session);
    let format = match fields.get("format").map(String::as_str) {
        Some("csv" | "csv_3_1") => EtsFormat::Csv31,
        Some("xml" | "ga_xml_01") => EtsFormat::GaXml01,
        Some(other) => return Err(format!("unsupported ETS format: {other}")),
        None if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("xml")) =>
        {
            EtsFormat::GaXml01
        }
        None => EtsFormat::Csv31,
    };
    let encoding = match fields.get("encoding").map(String::as_str) {
        None | Some("utf8" | "utf-8") => CsvEncoding::Utf8,
        Some("latin1" | "latin-1") => CsvEncoding::Latin1,
        Some(other) => return Err(format!("unsupported ETS encoding: {other}")),
    };
    if format == EtsFormat::GaXml01 && matches!(encoding, CsvEncoding::Latin1) {
        return Err("XML must use UTF-8".into());
    }
    let preview = ets_import::prepare(database, path.clone(), format, encoding)?;
    let summary = preview.summary();
    let samples = preview.sample_lines();
    let handle = session_handle(id)?;
    let mut session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    session.pending_write = None;
    session.pending_import = Some((path.to_string_lossy().into_owned(), preview));
    drop(session);
    Ok(json!({
        "format": format.as_str(),
        "summary": summary,
        "samples": samples,
    }))
}

fn import_capture(fields: &HashMap<String, String>) -> Result<Value, String> {
    let id = required(fields, "session")?;
    let path = required(fields, "path")?;
    let handle = session_handle(id)?;
    let mut session = handle
        .lock()
        .map_err(|_| "Apple bridge session is unavailable".to_owned())?;
    let (preview_path, _) = session
        .pending_import
        .as_ref()
        .ok_or_else(|| "prepare a fresh ETS import preview first".to_owned())?;
    if preview_path != path {
        return Err("import path differs from the preview; prepare again".into());
    }
    let (_, preview) = session
        .pending_import
        .take()
        .expect("preview checked above");
    let outcome = ets_import::commit(preview)?;
    session.pending_write = None;
    drop(session);
    Ok(json!({
        "revision": outcome.revision,
        "groupCount": outcome.groups,
        "detail": outcome.notice(),
    }))
}

fn daemon_action(fields: &HashMap<String, String>) -> Result<Value, String> {
    use interface::DaemonRequest;
    let request = match required(fields, "action")? {
        "status" => DaemonRequest::View,
        "stop" if fields.get("confirmed").is_some_and(|v| v == "true") => DaemonRequest::Stop,
        _ => return Err("Confirm stopping the daemon first".into()),
    };
    let view = interface::daemon_control()(request)?;
    let samples = view
        .as_ref()
        .map(|view| view.what_stopping_ends(devknx::lifecycle::LeaseKind::Gui));
    Ok(json!({"running":view.is_some(),"samples":samples}))
}

fn capture_action(fields: &HashMap<String, String>) -> Result<Value, String> {
    use devknx::storage::{CaptureSide, CaptureSpan};
    use interface::{CaptureAnswer, CaptureRequest};
    let handle = session_handle(required(fields, "session")?)?;
    let session = handle
        .lock()
        .map_err(|_| "Session unavailable".to_owned())?;
    let op = required(fields, "op")?;
    let path = match &session.kind {
        SessionKind::Local(local) => local.database.clone(),
        SessionKind::Offline { database } if matches!(op, "project" | "older") => database.clone(),
        _ => return Err("This session does not support capture management".into()),
    };
    drop(session);
    let id = |name: &str| {
        required(fields, name)?
            .parse::<i64>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(|| format!("Invalid {name}"))
    };
    if op == "project" || op == "older" {
        let store = CaptureStore::open_existing(&path).map_err(|e| e.to_string())?;
        if op == "project" {
            let groups=store.project_groups().map_err(|e|e.to_string())?.into_iter().map(|g|json!({"address":g.notation,"name":g.name,"dpt":g.dpts.join(", "),"value":g.description})).collect::<Vec<_>>();
            let counts = store.counts().map_err(|e| e.to_string())?;
            return Ok(json!({"groups":groups,"events":counts.events,"losses":counts.losses}));
        }
        let captures = store
            .read_before(id("before")?, nonzero(PAGE_SIZE))
            .map_err(|e| e.to_string())?;
        return Ok(json!({"rows":display_stored(&store,captures)?}));
    }
    let span = match required(fields, "range")? {
        "all" => None,
        "older" => Some(CaptureSpan {
            side: CaptureSide::Above,
            line: id("line")?,
            through: None,
        }),
        "newer" => Some(CaptureSpan {
            side: CaptureSide::Below,
            line: id("line")?,
            through: Some(id("through")?),
        }),
        _ => return Err("Invalid capture range".into()),
    };
    let archive = fields.get("archive").is_none_or(|v| v != "false");
    let request = match (op, span) {
        ("counts", None) => CaptureRequest::Counts,
        ("counts", Some(span)) => CaptureRequest::CountAround { span },
        ("erase", _) if fields.get("confirmed").is_none_or(|v| v != "true") => {
            return Err("Confirm the deletion first".into());
        }
        ("erase", None) => CaptureRequest::Clear { archive },
        ("erase", Some(span)) => CaptureRequest::DeleteAround { span, archive },
        _ => return Err("Unknown capture action".into()),
    };
    match interface::capture_control()(&path, request)? {
        CaptureAnswer::Counts { events, losses } | CaptureAnswer::SpanCounts { events, losses } => {
            Ok(json!({"events":events,"losses":losses}))
        }
        CaptureAnswer::Cleared {
            events,
            losses,
            archive,
        }
        | CaptureAnswer::Deleted {
            events,
            losses,
            archive,
        } => Ok(json!({"events":events,"losses":losses,"archive":archive})),
    }
}

fn rest_action(fields: &HashMap<String, String>) -> Result<Value, String> {
    let status = match required(fields, "action")? {
        "status" => interface::rest_status()?,
        "disable" => interface::rest_disable()?,
        "enable" => {
            let endpoint = fields
                .get("endpoint")
                .map(|endpoint| canonical_endpoint(endpoint))
                .transpose()?;
            let database = fields.get("database").map(PathBuf::from);
            let bind = fields.get("bind").map_or("127.0.0.1:8765", String::as_str);
            let token = fields
                .get("token_env")
                .map(|name| {
                    std::env::var(name)
                        .map_err(|_| format!("environment variable {name} is unavailable"))
                })
                .transpose()?;
            let allow_remote_writes = fields
                .get("allow_remote_writes")
                .is_some_and(|value| value == "1");
            interface::rest_enable(
                endpoint.as_deref(),
                database,
                bind,
                token,
                allow_remote_writes,
            )?
        }
        action => return Err(format!("unknown REST action: {action}")),
    };
    Ok(rest_status_json(&status))
}

fn rest_status_json(status: &devknx::control::RestStatus) -> Value {
    json!({
        "enabled": status.enabled,
        "endpoint": status.endpoint,
        "bind": status.bind.map(|bind| bind.to_string()),
        "allow_remote_writes": status.allow_remote_writes,
    })
}

fn registry() -> Result<std::sync::MutexGuard<'static, SessionMap>, String> {
    SESSIONS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .map_err(|_| "Apple bridge session registry is unavailable".into())
}

fn session_handle(id: &str) -> Result<Arc<Mutex<BridgeSession>>, String> {
    registry()?
        .get(id)
        .cloned()
        .ok_or_else(|| "unknown session".to_owned())
}

fn required<'a>(fields: &'a HashMap<String, String>, name: &str) -> Result<&'a str, String> {
    fields
        .get(name)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("missing string field: {name}"))
}

const fn nonzero(value: u32) -> std::num::NonZeroU32 {
    std::num::NonZeroU32::new(value).expect("fixed page size is positive")
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        output.push(char::from(DIGITS[usize::from(*byte >> 4)]));
        output.push(char::from(DIGITS[usize::from(*byte & 0x0f)]));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(input: &str) -> Value {
        serde_json::from_str(&request(input)).expect("bridge response must be JSON")
    }

    fn demo_session() -> String {
        response(r#"{"op":"open","demo":"1"}"#)["session"]
            .as_str()
            .expect("demo session ID")
            .to_owned()
    }

    #[test]
    fn rejects_non_string_fields_and_non_object_requests() {
        assert!(response(r"[]")["error"].is_string());
        assert!(response(r#"{"op":"open","demo":true}"#)["error"].is_string());
    }

    #[test]
    fn demo_poll_and_write_are_isolated_and_preview_bound() {
        let session = demo_session();
        let first = response(&format!(
            r#"{{"op":"poll","session":"{session}","after":"0"}}"#
        ));
        assert_eq!(first["state"], "demo");
        assert_eq!(first["groups"].as_array().unwrap().len(), 5);
        assert_eq!(first["rows"].as_array().unwrap().len(), 5);

        let preview = response(&format!(
            r#"{{"op":"preview","session":"{session}","address":"1/0/1","dpt":"","value":"true"}}"#
        ));
        let frame = preview["frame"].as_str().expect("preview frame");
        assert_eq!(frame, frame.to_ascii_lowercase());
        let stale = response(&format!(
            r#"{{"op":"write","session":"{session}","address":"1/0/2","dpt":"","value":"true","frame":"{frame}"}}"#
        ));
        assert!(stale["error"].as_str().unwrap().contains("latest preview"));
        let sent = response(&format!(
            r#"{{"op":"write","session":"{session}","address":"1/0/1","dpt":"","value":"true","frame":"{frame}"}}"#
        ));
        assert_eq!(sent["frame"], frame);
        let replay = response(&format!(
            r#"{{"op":"write","session":"{session}","address":"1/0/1","dpt":"","value":"true","frame":"{frame}"}}"#
        ));
        assert!(
            replay["error"]
                .as_str()
                .unwrap()
                .contains("fresh write preview")
        );
        let _ = response(&format!(r#"{{"op":"close","session":"{session}"}}"#));
    }

    #[test]
    fn offline_mode_requires_an_existing_capture_database() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("offline.sqlite");
        drop(CaptureStore::open(&database, nonzero(100)).unwrap());
        let opened = response(&format!(
            r#"{{"op":"open","offline":"1","database":"{}"}}"#,
            database.display()
        ));
        let session = opened["session"].as_str().expect("offline session");
        let polled = response(&format!(
            r#"{{"op":"poll","session":"{session}","after":"0"}}"#
        ));
        assert_eq!(polled["state"], "offline");
        assert!(polled.get("groups").is_none());
        let project = response(&format!(r#"{{"op":"project","session":"{session}"}}"#));
        assert_eq!(project["groups"], serde_json::json!([]));
        let older = response(&format!(
            r#"{{"op":"older","session":"{session}","before":"1"}}"#
        ));
        assert_eq!(older["rows"], serde_json::json!([]));
        let erase = response(&format!(
            r#"{{"op":"erase","session":"{session}","range":"all","confirmed":"true"}}"#
        ));
        assert!(erase["error"].is_string());
        let _ = response(&format!(r#"{{"op":"close","session":"{session}"}}"#));
    }

    #[test]
    fn preview_uses_demo_declared_dpt_and_known_address() {
        let session = demo_session();
        let wrong_dpt = response(&format!(
            r#"{{"op":"preview","session":"{session}","address":"1/0/1","dpt":"5.001","value":"10"}}"#
        ));
        assert!(wrong_dpt["error"].is_string());
        let unknown = response(&format!(
            r#"{{"op":"preview","session":"{session}","address":"1/0/3","dpt":"","value":"true"}}"#
        ));
        assert!(unknown["error"].is_string());
        let _ = response(&format!(r#"{{"op":"close","session":"{session}"}}"#));
    }
}

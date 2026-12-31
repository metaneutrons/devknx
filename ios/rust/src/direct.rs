// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

//! Mobile sessions own the shared Rust capture service in-process.
use super::{encode_hex, required_string};
use devknx::{
    ets::parse_group_address,
    ipc::IpcMessage,
    operations::{OperationOrigin, OperationRequest, prepare},
    service::{CaptureService, ConnectionState, LiveCapture, OperationEnvelope, ReconnectPolicy},
    storage::CaptureStore,
};
use knx_rs_ip::{ConnectionSpec, discovery, parse_url};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::Ipv4Addr,
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tokio::{
    runtime::Runtime,
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};
type Response = Result<Value, String>;
static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);
fn err(e: impl ToString) -> String {
    e.to_string()
}
struct Worker {
    state: watch::Receiver<ConnectionState>,
    commands: mpsc::Sender<OperationEnvelope>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}
struct Session {
    runtime: Runtime,
    directory: tempfile::TempDir,
    spec: ConnectionSpec,
    worker: Option<Worker>,
    pending: Option<(String, String, String, String)>,
}
impl Session {
    fn start(&mut self) -> Result<(), String> {
        self.stop();
        let store = CaptureStore::open(
            &self.directory.path().join("bus.sqlite"),
            5000u32.try_into().unwrap(),
        )
        .map_err(err)?;
        let mut service = CaptureService::new(
            self.spec.clone(),
            Some(store),
            ReconnectPolicy::default(),
            256usize.try_into().unwrap(),
        );
        let state = service.subscribe_state();
        let commands = service.operation_sender();
        let (stop, rx) = oneshot::channel();
        let task = self.runtime.spawn(async move {
            let _ = service
                .run_until(async {
                    let _ = rx.await;
                })
                .await;
        });
        self.worker = Some(Worker {
            state,
            commands,
            stop,
            task,
        });
        Ok(())
    }
    fn stop(&mut self) {
        self.pending = None;
        if let Some(w) = self.worker.take() {
            let _ = w.stop.send(());
            self.runtime.block_on(async {
                let mut task = w.task;
                if tokio::time::timeout(Duration::from_secs(3), &mut task)
                    .await
                    .is_err()
                {
                    task.abort();
                    let _ = task.await;
                }
            });
        }
    }
    fn poll(&mut self, after: i64) -> Response {
        let status = self
            .worker
            .as_mut()
            .map(|w| w.state.borrow_and_update().clone())
            .unwrap_or(ConnectionState::Stopped);
        let (state, detail) = match status {
            ConnectionState::Connected { endpoint } => ("connected", endpoint.to_string()),
            ConnectionState::WaitingRetry { reason, delay } => {
                ("retrying", format!("{reason} · {} s", delay.as_secs()))
            }
            ConnectionState::StorageFailed { reason } => ("offline", reason),
            ConnectionState::Stopped => ("offline", String::new()),
            _ => ("retrying", String::new()),
        };
        if state != "connected" {
            self.pending = None;
        }
        let store =
            CaptureStore::open_existing(&self.directory.path().join("bus.sqlite")).map_err(err)?;
        let records = store
            .read_after(after, 500u32.try_into().unwrap())
            .map_err(err)?;
        let gap = records
            .first()
            .is_some_and(|r| r.id > after.saturating_add(1));
        let mut rows = Vec::new();
        for r in records {
            let message = IpcMessage::from(&LiveCapture {
                id: Some(r.id),
                event: r.event,
            });
            let mut row = serde_json::to_value(message).map_err(err)?;
            // Show payload bytes without assigning a DPT the project never supplied.
            let value = row["raw_cemi"]
                .as_str()
                .and_then(devknx::enrichment::raw_group_value)
                .map(|bytes| format!("0x{}", encode_hex(&bytes)));
            row["enrichment"] = json!({"dpts":[], "value":value});
            rows.push(row);
        }
        Ok(json!({"rows":rows,"state":state,"detail":detail,"gap":gap}))
    }
    fn command(&mut self, op: &str, v: &Value) -> Response {
        let w = self.worker.as_ref().ok_or("Disconnected")?;
        if w.state.has_changed().unwrap_or(true) {
            self.pending = None;
        }
        if !matches!(*w.state.borrow(), ConnectionState::Connected { .. }) {
            return Err("Not connected".into());
        }
        let address = required_string(v, "address")?;
        let address_raw = parse_group_address(address).map_err(err)?.raw();
        let request = if op == "read" {
            OperationRequest::Read {
                address_raw,
                timeout_ms: 2000,
            }
        } else {
            let dpt = required_string(v, "dpt")?;
            let value = required_string(v, "value")?;
            let prepared = prepare(
                OperationRequest::TypedWrite {
                    address_raw,
                    dpt: Some(dpt.into()),
                    value: value.into(),
                },
                None,
            )
            .map_err(err)?;
            let frame = encode_hex(prepared.frame.as_bytes());
            let preview = (address.into(), dpt.into(), value.into(), frame.clone());
            if op == "preview" {
                self.pending = Some(preview);
                return Ok(json!({"frame":frame}));
            }
            if self.pending.take() != Some(preview) || required_string(v, "frame")? != frame {
                return Err("Preview the write again before sending.".into());
            }
            prepared.request
        };
        let (response, rx) = oneshot::channel();
        w.commands
            .try_send(OperationEnvelope {
                request,
                origin: OperationOrigin::LocalIpc,
                response,
            })
            .map_err(err)?;
        let receipt = self
            .runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(10), rx).await })
            .map_err(|_| "Send status unknown. Check the bus before retrying.")?
            .map_err(err)??;
        Ok(json!({"frame":encode_hex(&receipt.raw_cemi)}))
    }
}
fn runtime() -> Result<Runtime, String> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(err)
}
pub(super) fn handle(op: &str, v: &Value) -> Response {
    if op == "discover" {
        let mut list = runtime()?
            .block_on(discovery::discover(Ipv4Addr::UNSPECIFIED))
            .map_err(err)?;
        list.sort_by_key(|g| g.address);
        list.dedup_by_key(|g| g.address);
        return Ok(
            json!({"gateways":list.into_iter().map(|g|json!({"address":g.address.ip().to_string(),"port":g.address.port().to_string(),"name":g.name,"individual":knx_rs_core::address::IndividualAddress::from_raw(g.individual_address).to_string()})).collect::<Vec<_>>()}),
        );
    }
    let mut sessions = SESSIONS.lock().map_err(|_| "Session unavailable")?;
    if op == "open" {
        let spec = parse_url(required_string(v, "endpoint")?).map_err(err)?;
        match &spec {
            ConnectionSpec::Tunnel(addr)
                if !addr.ip().is_multicast() && !addr.ip().is_unspecified() && addr.port() != 0 => {
            }
            ConnectionSpec::Router(addr) if addr.ip().is_multicast() && addr.port() != 0 => {}
            _ => return Err("Invalid KNX endpoint".into()),
        }
        let directory = tempfile::tempdir().map_err(err)?;
        let id = format!(
            "direct-{}",
            directory.path().file_name().unwrap().to_string_lossy()
        );
        let mut s = Session {
            runtime: runtime()?,
            directory,
            spec,
            worker: None,
            pending: None,
        };
        s.start()?;
        sessions.insert(id.clone(), s);
        return Ok(json!({"session":id}));
    }
    let id = required_string(v, "session")?;
    let s = sessions.get_mut(id).ok_or("Session closed")?;
    match op {
        "poll" => s.poll(required_string(v, "after")?.parse().map_err(err)?),
        "project" => Ok(json!({"groups":[]})),
        "disconnect" => {
            s.stop();
            Ok(json!({"state":"offline"}))
        }
        "reconnect" => {
            s.start()?;
            Ok(json!({"state":"retrying"}))
        }
        "close" => {
            s.stop();
            sessions.remove(id);
            Ok(json!({"closed":true}))
        }
        "read" | "write" | "preview" => s.command(op, v),
        _ => Err("Unsupported bus command".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knx_rs_core::{
        address::{DestinationAddress, GroupAddress, IndividualAddress},
        cemi::CemiFrame,
        message::MessageCode,
        types::Priority,
    };
    use knx_rs_ip::DeviceServer;
    #[test]
    fn local_tunnel() {
        let rt = runtime().unwrap();
        let server = rt
            .block_on(DeviceServer::start_at("127.0.0.1:0".parse().unwrap()))
            .unwrap();
        let id = handle(
            "open",
            &json!({"endpoint":format!("tunnel://{}",server.local_addr())}),
        )
        .unwrap()["session"]
            .clone();
        let mut fields =
            json!({"session":id,"after":"0","address":"1/0/1","dpt":"1.001","value":"1"});
        let wait = |key: &str| {
            for _ in 0..150 {
                let reply = handle("poll", &json!({"session":id,"after":"0"})).unwrap();
                if (key == "connected" && reply["state"] == "connected")
                    || (key == "data" && reply["rows"][0]["id"] == 1)
                {
                    return reply;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("no {key}");
        };
        wait("connected");
        rt.block_on(server.send_frame(CemiFrame::new_l_data(
            MessageCode::LDataInd,
            IndividualAddress::from_raw(0x1101),
            DestinationAddress::Group(GroupAddress::from_raw(0x0801)),
            Priority::Low,
            &[0x00, 0x80, 42],
        )))
        .unwrap();
        let captured = wait("data");
        assert_eq!(captured["rows"][0]["source"], "1.1.1");
        assert_eq!(captured["rows"][0]["enrichment"]["value"], "0x2a");
        assert!(handle("write", &fields).is_err());
        fields["frame"] = handle("preview", &fields).unwrap()["frame"].clone();
        handle("write", &fields).unwrap();
        assert!(handle("write", &fields).is_err());
        handle("read", &fields).unwrap();
        handle("disconnect", &fields).unwrap();
        assert_eq!(handle("poll", &fields).unwrap()["state"], "offline");
        handle("reconnect", &fields).unwrap();
        wait("connected");
        handle("close", &fields).unwrap();
        assert!(handle("poll", &fields).is_err());
        rt.block_on(server.stop());
    }
}

#[cfg(test)]
#[test]
#[ignore = "manual iOS Simulator integration fixture, loopback only"]
fn simulator_gateway() {
    use knx_rs_core::{
        address::{DestinationAddress, GroupAddress, IndividualAddress},
        cemi::CemiFrame,
        message::MessageCode,
        types::Priority,
    };
    use knx_rs_ip::DeviceServer;
    runtime().unwrap().block_on(async {
        let server = DeviceServer::start_at("127.0.0.1:43671".parse().unwrap())
            .await
            .unwrap();
        for n in 0..120u8 {
            let frame = CemiFrame::new_l_data(
                MessageCode::LDataInd,
                IndividualAddress::from_raw(0x1101),
                DestinationAddress::Group(GroupAddress::from_raw(0x0801)),
                Priority::Low,
                &[0x00, 0x80, n],
            );
            let _ = server.send_frame(frame).await;
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        server.stop().await;
    });
}

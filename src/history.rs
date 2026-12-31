// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

//! Read-only searches are independent of the live view and its scroll position.
use crate::interface::DisplayCapture;
use devknx::{
    enrichment::{CaptureEnrichment, enrich_capture},
    ipc::IpcMessage,
    service::LiveCapture,
    storage::CaptureStore,
};
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

pub fn display(message: IpcMessage, info: CaptureEnrichment) -> Option<DisplayCapture> {
    let IpcMessage::Capture {
        id,
        observed_at_ms,
        direction,
        source,
        destination,
        service,
        raw_cemi,
        ..
    } = message
    else {
        return None;
    };
    Some(DisplayCapture {
        id,
        timestamp_ms: observed_at_ms,
        direction,
        source,
        destination,
        service,
        label: info.group_name,
        dpts: info.dpts,
        value: info.value,
        raw_cemi,
    })
}

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub writes: bool,
    pub rows: Vec<DisplayCapture>,
    pub status: String,
    before: Option<i64>,
    pending: Option<mpsc::Receiver<Result<Page, String>>>,
    cancel: Arc<AtomicBool>,
}

struct Page {
    rows: Vec<DisplayCapture>,
    before: Option<i64>,
    scanned: usize,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Search {
    pub fn start(&mut self, path: &Path, query: &str, writes: bool) {
        *self = Self::default();
        self.writes = writes;
        query.trim().clone_into(&mut self.query);
        self.before = Some(i64::MAX);
        self.more(path);
    }

    pub const fn has_more(&self) -> bool {
        self.before.is_some() && self.pending.is_none()
    }

    pub fn more(&mut self, path: &Path) {
        let Some(before) = self.before.take() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let path = path.to_owned();
        let query = self.query.clone();
        let cancel = Arc::clone(&self.cancel);
        self.status = "Searching saved telegrams…".into();
        let scan_fn = scan;
        #[cfg(feature = "gui")]
        let scan_fn = if self.writes { sent } else { scan_fn };
        std::thread::spawn(move || {
            let _ = tx.send(scan_fn(&path, &query, before, &cancel).map_err(|e| e.to_string()));
        });
    }

    pub fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Search stopped".to_owned()),
        };
        self.pending = None;
        match result {
            Ok(page) => {
                self.before = page.before;
                self.rows = page.rows;
                let end = if self.has_more() {
                    "continue for older telegrams"
                } else {
                    "end of history"
                };
                self.status = format!(
                    "{} matches · {} checked · {end}",
                    self.rows.len(),
                    page.scanned
                );
            }
            Err(error) => self.status = error,
        }
    }
}

fn scan(
    path: &Path,
    query: &str,
    mut before: i64,
    cancel: &AtomicBool,
) -> Result<Page, Box<dyn std::error::Error>> {
    let store = CaptureStore::open_existing(path)?;
    let mut page = Page {
        rows: Vec::new(),
        before: None,
        scanned: 0,
    };
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(page);
        }
        let batch = store.read_before(before, NonZeroU32::new(256).unwrap())?;
        if batch.is_empty() {
            return Ok(page);
        }
        for item in batch.into_iter().rev() {
            before = item.id;
            page.scanned += 1;
            let msg = IpcMessage::from(&LiveCapture {
                id: Some(before),
                event: item.event,
            });
            let info = enrich_capture(&msg, &store)?;
            if let Some(row) = display(msg, info)
                && row.matches(query)
            {
                page.rows.push(row);
                if page.rows.len() == 200 {
                    page.before = Some(before);
                    return Ok(page);
                }
            }
        }
    }
}

#[cfg(feature = "gui")]
fn sent(
    path: &Path,
    query: &str,
    mut before: i64,
    cancel: &AtomicBool,
) -> Result<Page, Box<dyn std::error::Error>> {
    use devknx::{enrichment::raw_group_value, ets::parse_dpt};
    use knx_rs_core::{address::GroupAddress, dpt};
    let store = CaptureStore::open_existing(path)?;
    let mut page = Page {
        rows: Vec::new(),
        before: None,
        scanned: 0,
    };
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(page);
        }
        let batch = store.sent_before(before, NonZeroU32::new(256).unwrap())?;
        if batch.is_empty() {
            return Ok(page);
        }
        for item in batch {
            before = item.id;
            page.scanned += 1;
            let address = GroupAddress::from_raw(item.address_raw);
            let dpts: Vec<_> = item.dpt.into_iter().collect();
            let value = dpts.first().and_then(|id| {
                let payload = raw_group_value(&item.raw_cemi)?;
                dpt::decode(parse_dpt(id).ok()?, &payload)
                    .ok()
                    .map(|v| v.to_string())
            });
            let row = DisplayCapture {
                id: Some(item.id),
                timestamp_ms: item.started_at_ms.try_into().unwrap_or_default(),
                direction: "Sent".into(),
                source: item.origin,
                destination: address.to_string(),
                service: "Write".into(),
                label: store.ets_group(address)?.map(|group| group.name),
                dpts,
                value,
                raw_cemi: item.raw_cemi,
            };
            if row.matches(query) {
                page.rows.push(row);
                if page.rows.len() == 200 {
                    page.before = Some(before);
                    return Ok(page);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;
    use std::sync::atomic::AtomicBool;

    use knx_rs_core::address::{DestinationAddress, GroupAddress, IndividualAddress};
    use knx_rs_core::cemi::CemiFrame;
    use knx_rs_core::message::MessageCode;
    use knx_rs_core::types::Priority;

    use super::{Page, scan};
    use devknx::capture::{CaptureEndpoint, CaptureEvent};
    use devknx::ets::{CsvEncoding, EtsCatalog, EtsFormat};
    use devknx::storage::CaptureStore;

    const ADDRESS_RAW: u16 = 0x0a03;
    const OTHER_ADDRESS_RAW: u16 = 0x0a04;

    fn nonzero(value: u32) -> NonZeroU32 {
        NonZeroU32::new(value).expect("fixture limits are positive")
    }

    fn tunnel() -> CaptureEndpoint {
        CaptureEndpoint::Tunnel("192.0.2.1:3671".parse().unwrap())
    }

    fn capture(address_raw: u16, apdu: &[u8]) -> CaptureEvent {
        let frame = CemiFrame::new_l_data(
            MessageCode::LDataInd,
            IndividualAddress::from_raw(0x1101),
            DestinationAddress::Group(GroupAddress::from_raw(address_raw)),
            Priority::Low,
            apdu,
        );
        CaptureEvent::received(tunnel(), frame)
    }

    fn catalog(name: &str, address: &str) -> EtsCatalog {
        let xml = format!(
            "<GroupAddress-Export xmlns=\"http://knx.org/xml/ga-export/01\"><GroupRange Name=\"Main\"><GroupAddress Name=\"{name}\" Address=\"{address}\" Description=\"History fixture\" DPTs=\"DPST-1-1\" /></GroupRange></GroupAddress-Export>"
        );
        EtsCatalog::from_bytes(xml.as_bytes(), EtsFormat::GaXml01, CsvEncoding::Utf8).unwrap()
    }

    fn ids(page: &Page) -> Vec<i64> {
        page.rows.iter().map(|row| row.id.unwrap()).collect()
    }

    #[test]
    fn capture_search_pages_in_newest_first_order() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("history.sqlite");
        let mut store = CaptureStore::open(&path, nonzero(300)).unwrap();
        for value in 0..205_u8 {
            store
                .insert(&capture(ADDRESS_RAW, &[0, 0x80, value]))
                .unwrap();
        }
        drop(store);

        let cancelled = AtomicBool::new(false);
        let first = scan(&path, "", i64::MAX, &cancelled).unwrap();
        assert_eq!(ids(&first), (6..=205).rev().collect::<Vec<_>>());
        assert_eq!(first.scanned, 200);
        assert_eq!(first.before, Some(6));

        let second = scan(&path, "", first.before.unwrap(), &cancelled).unwrap();
        assert_eq!(ids(&second), (1..=5).rev().collect::<Vec<_>>());
        assert_eq!(second.scanned, 5);
        assert_eq!(second.before, None);
    }

    #[test]
    fn capture_search_reaches_a_match_older_than_the_visible_buffer() {
        // The GUI keeps 5,000 captures in its visible buffer. This match is
        // placed at ID 1, with enough newer rows to put it outside that buffer.
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("full-history.sqlite");
        let mut store = CaptureStore::open(&path, nonzero(5_001)).unwrap();
        store
            .import_ets(&catalog("Older-Only Marker", "1/2/3"))
            .unwrap();
        assert_eq!(store.insert(&capture(ADDRESS_RAW, &[0, 0x81])).unwrap(), 1);
        for value in 0..5_000_u32 {
            store
                .insert(&capture(
                    OTHER_ADDRESS_RAW,
                    &[0, 0x80, value.to_le_bytes()[0]],
                ))
                .unwrap();
        }
        drop(store);

        let page = scan(
            &path,
            "older-only marker",
            i64::MAX,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(ids(&page), [1]);
        assert_eq!(page.rows[0].label.as_deref(), Some("Older-Only Marker"));
        assert_eq!(page.rows[0].value.as_deref(), Some("true"));
        assert_eq!(page.scanned, 5_001);
        assert_eq!(page.before, None);
    }

    #[cfg(feature = "gui")]
    #[test]
    fn sent_history_pages_typed_writes_decodes_dpt_and_excludes_other_attempts() {
        use devknx::operations::{OperationRequest, RawPayload, prepare};

        fn typed_frame(value: &str) -> Vec<u8> {
            prepare(
                OperationRequest::TypedWrite {
                    address_raw: ADDRESS_RAW,
                    dpt: Some("1.001".to_owned()),
                    value: value.to_owned(),
                },
                None,
            )
            .unwrap()
            .frame
            .as_bytes()
            .to_vec()
        }

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sent-history.sqlite");
        let mut store = CaptureStore::open(&path, nonzero(1)).unwrap();
        store.import_ets(&catalog("Status", "1/2/3")).unwrap();

        let mut successful = Vec::new();
        for index in 0..205 {
            let value = if index % 2 == 0 { "false" } else { "true" };
            let frame = typed_frame(value);
            let id = store
                .start_operation_audit("test", "typed_write", ADDRESS_RAW, Some("1.001"), &frame)
                .unwrap();
            store.finish_operation_audit(id, true, None).unwrap();
            successful.push(id);
        }

        let failed = store
            .start_operation_audit(
                "test",
                "typed_write",
                ADDRESS_RAW,
                Some("1.001"),
                &typed_frame("true"),
            )
            .unwrap();
        store
            .finish_operation_audit(failed, false, Some("fixture failure"))
            .unwrap();

        let read = prepare(
            OperationRequest::Read {
                address_raw: ADDRESS_RAW,
                timeout_ms: 100,
            },
            None,
        )
        .unwrap();
        let read_id = store
            .start_operation_audit("test", "read", ADDRESS_RAW, None, read.frame.as_bytes())
            .unwrap();
        store.finish_operation_audit(read_id, true, None).unwrap();

        let raw = prepare(
            OperationRequest::RawWrite {
                address_raw: ADDRESS_RAW,
                payload: RawPayload::Inline(1),
            },
            None,
        )
        .unwrap();
        let raw_id = store
            .start_operation_audit("test", "raw_write", ADDRESS_RAW, None, raw.frame.as_bytes())
            .unwrap();
        store.finish_operation_audit(raw_id, true, None).unwrap();

        let pending_id = store
            .start_operation_audit(
                "test",
                "typed_write",
                ADDRESS_RAW,
                Some("1.001"),
                &typed_frame("true"),
            )
            .unwrap();
        drop(store);

        let cancelled = AtomicBool::new(false);
        let first = super::sent(&path, "", i64::MAX, &cancelled).unwrap();
        let expected_first: Vec<_> = successful.iter().rev().take(200).copied().collect();
        assert_eq!(ids(&first), expected_first);
        assert_eq!(first.scanned, 200);
        assert_eq!(first.before, expected_first.last().copied());
        assert_eq!(first.rows[0].dpts, ["1.001"]);
        assert_eq!(first.rows[0].value.as_deref(), Some("false"));
        assert_eq!(first.rows[1].value.as_deref(), Some("true"));
        assert_eq!(first.rows[0].label.as_deref(), Some("Status"));
        assert!(first.rows.iter().all(|row| row.service == "Write"));

        let second = super::sent(&path, "", first.before.unwrap(), &cancelled).unwrap();
        let expected_second: Vec<_> = successful.iter().rev().skip(200).copied().collect();
        assert_eq!(ids(&second), expected_second);
        assert_eq!(second.scanned, 5);
        assert_eq!(second.before, None);
        assert!(!ids(&second).contains(&failed));
        assert!(!ids(&second).contains(&read_id));
        assert!(!ids(&second).contains(&raw_id));
        assert!(!ids(&second).contains(&pending_id));
    }
}

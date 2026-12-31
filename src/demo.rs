// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

//! An isolated, in-memory KNX demonstration for the desktop interface.
//!
//! The demo uses the normal DPT and cEMI encoders to make realistic display
//! rows. It never opens a capture store, IPC connection, socket, or live bus.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use knx_rs_core::address::{DestinationAddress, GroupAddress, IndividualAddress};
use knx_rs_core::apdu::{GroupValueApdu, GroupValuePayload};
use knx_rs_core::cemi::CemiFrame;
use knx_rs_core::message::MessageCode;
use knx_rs_core::types::Priority;

use crate::interface::DisplayCapture;
use devknx::ets::{EtsGroup, parse_dpt, parse_group_address};
use devknx::operations::{OperationRequest, PreparedOperation, prepare};

const CONTROL_ADDRESS: u16 = 0x1101;
const ACTUATOR_ADDRESS: u16 = 0x1102;
const SENSOR_ADDRESS: u16 = 0x110a;
const TICK_INTERVAL: Duration = Duration::from_secs(5);
const HISTORY_LIMIT: usize = 250;

/// Kind of demo group object, for choosing a suitable GUI control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoKind {
    /// A one-bit switching object.
    Light,
    /// A percentage position object.
    Blind,
    /// A temperature value in degrees Celsius.
    Temperature,
}

/// Current value and ETS-style metadata for one simulated group address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemoGroup {
    /// Three-level KNX group address.
    pub address: String,
    /// Friendly group-object name.
    pub name: String,
    /// Declared datapoint type, in ETS notation.
    pub dpt: String,
    /// Semantic type used by the demo view to select a control.
    pub kind: DemoKind,
    /// Current typed value in the same form accepted by the write encoder.
    pub value: String,
    address_raw: u16,
}

impl DemoGroup {
    fn ets_group(&self) -> EtsGroup {
        EtsGroup {
            address_raw: self.address_raw,
            notation: self.address.clone(),
            name: self.name.clone(),
            description: String::new(),
            hierarchy: Vec::new(),
            dpts: vec![self.dpt.clone()],
        }
    }
}

/// Fully offline interactive KNX demo state.
pub struct DemoModel {
    groups: Vec<DemoGroup>,
    rows: Vec<DisplayCapture>,
    next_id: i64,
    next_tick: Instant,
    temperature_sample: u8,
}

struct DemoTelegram<'a> {
    group_index: usize,
    payload: &'a [u8],
    direction: &'a str,
    service: &'a str,
    source: u16,
    value: Option<String>,
    message_code: MessageCode,
}

impl Default for DemoModel {
    fn default() -> Self {
        Self::new()
    }
}

impl DemoModel {
    /// Create a demonstration with lights, blinds, a temperature sensor, and
    /// an initial set of received telegrams.
    #[must_use]
    pub fn new() -> Self {
        let mut model = Self {
            groups: vec![
                DemoGroup {
                    address: "1/0/1".into(),
                    name: "Living room ceiling".into(),
                    dpt: "DPT-1-1".into(),
                    kind: DemoKind::Light,
                    value: "false".into(),
                    address_raw: 0x0801,
                },
                DemoGroup {
                    address: "1/0/2".into(),
                    name: "Kitchen pendant".into(),
                    dpt: "DPT-1-1".into(),
                    kind: DemoKind::Light,
                    value: "false".into(),
                    address_raw: 0x0802,
                },
                DemoGroup {
                    address: "1/1/1".into(),
                    name: "Living room blind position".into(),
                    dpt: "DPT-5-1".into(),
                    kind: DemoKind::Blind,
                    value: "35".into(),
                    address_raw: 0x0901,
                },
                DemoGroup {
                    address: "1/1/2".into(),
                    name: "Bedroom blind position".into(),
                    dpt: "DPT-5-1".into(),
                    kind: DemoKind::Blind,
                    value: "0".into(),
                    address_raw: 0x0902,
                },
                DemoGroup {
                    address: "1/2/1".into(),
                    name: "Living room temperature".into(),
                    dpt: "DPT-9-1".into(),
                    kind: DemoKind::Temperature,
                    value: "21.5".into(),
                    address_raw: 0x0a01,
                },
            ],
            rows: Vec::new(),
            next_id: 1,
            next_tick: Instant::now() + TICK_INTERVAL,
            temperature_sample: 0,
        };

        // Populate the monitor with a compact, plausible startup snapshot.
        // These are synthetic incoming frames and are never persisted.
        for index in 0..model.groups.len() {
            let value = model.groups[index].value.clone();
            let source = if model.groups[index].kind == DemoKind::Temperature {
                SENSOR_ADDRESS
            } else {
                ACTUATOR_ADDRESS
            };
            let _ = model.record_device_write(index, &value, source);
        }
        model
    }

    /// Available simulated group objects in stable display order.
    #[must_use]
    pub fn groups(&self) -> &[DemoGroup] {
        &self.groups
    }

    /// Recent synthetic telegrams, oldest first.
    #[must_use]
    pub fn rows(&self) -> &[DisplayCapture] {
        &self.rows
    }

    /// Emit one simulated sensor telegram every five seconds when due.
    /// Call this from the desktop frame update loop.
    pub fn tick(&mut self) {
        let now = Instant::now();
        if now < self.next_tick {
            return;
        }

        self.next_tick = now + TICK_INTERVAL;
        let samples = ["21.6", "21.7", "21.6", "21.5"];
        let value = samples[usize::from(self.temperature_sample) % samples.len()];
        self.temperature_sample = self.temperature_sample.wrapping_add(1);
        if let Some(index) = self
            .groups
            .iter()
            .position(|group| group.kind == DemoKind::Temperature)
        {
            let _ = self.record_device_write(index, value, SENSOR_ADDRESS);
        }
    }

    /// Simulate a group read and an immediate response from the virtual device.
    /// The returned value is the current value in typed DPT form.
    pub fn read(&mut self, address: &str) -> Result<String, String> {
        let index = self.group_index(address)?;
        let group = self.groups[index].clone();
        let prepared = prepare(
            OperationRequest::Read {
                address_raw: group.address_raw,
                timeout_ms: 1_000,
            },
            Some(&group.ets_group()),
        )
        .map_err(|error| error.to_string())?;
        self.record_prepared(
            index,
            &prepared,
            "sent",
            "Read",
            CONTROL_ADDRESS,
            "Read request",
        )?;

        let value = group.value.clone();
        let response = Self::typed_payload(&group, &value, true)?;
        let source = if group.kind == DemoKind::Temperature {
            SENSOR_ADDRESS
        } else {
            ACTUATOR_ADDRESS
        };
        self.record_payload(DemoTelegram {
            group_index: index,
            payload: &response,
            direction: "received",
            service: "Response",
            source,
            value: Some(value.clone()),
            message_code: MessageCode::LDataInd,
        })?;
        Ok(value)
    }

    /// Simulate a typed group write. Only known demo addresses and their
    /// declared DPTs are accepted. No live operation path is reachable here.
    pub fn write(&mut self, address: &str, dpt: &str, value: &str) -> Result<(), String> {
        let index = self.group_index(address)?;
        let group = &self.groups[index];
        let prepared = prepare(
            OperationRequest::TypedWrite {
                address_raw: group.address_raw,
                dpt: if dpt.trim().is_empty() {
                    None
                } else {
                    Some(dpt.trim().to_owned())
                },
                value: value.to_owned(),
            },
            Some(&group.ets_group()),
        )
        .map_err(|error| error.to_string())?;
        let normalized = Self::normalized_value(&prepared)?;
        self.record_prepared(
            index,
            &prepared,
            "sent",
            "Write",
            CONTROL_ADDRESS,
            &normalized,
        )?;
        self.groups[index].value = normalized;
        Ok(())
    }

    /// Toggle a demo light and return its resulting state.
    pub fn toggle_light(&mut self, address: &str) -> Result<bool, String> {
        let index = self.group_index(address)?;
        let group = &self.groups[index];
        if group.kind != DemoKind::Light {
            return Err(format!("{} is not a demo light", group.address));
        }
        let current = parse_bool_value(&group.value)?;
        let next = !current;
        self.write(address, "", if next { "true" } else { "false" })?;
        Ok(next)
    }

    /// Simulate a blind-position write. Position is a DPT 5.001 percentage.
    pub fn set_blind(&mut self, address: &str, percent: f64) -> Result<(), String> {
        let index = self.group_index(address)?;
        if self.groups[index].kind != DemoKind::Blind {
            return Err(format!(
                "{} is not a demo blind",
                self.groups[index].address
            ));
        }
        if !percent.is_finite() || !(0.0..=100.0).contains(&percent) {
            return Err("Blind position must be between 0 and 100 percent".into());
        }
        self.write(address, "", &format!("{percent}"))
    }

    /// Simulate a temperature-sensor update in degrees Celsius.
    pub fn set_temperature(&mut self, address: &str, celsius: f64) -> Result<(), String> {
        let index = self.group_index(address)?;
        if self.groups[index].kind != DemoKind::Temperature {
            return Err(format!(
                "{} is not a demo temperature object",
                self.groups[index].address
            ));
        }
        if !celsius.is_finite() {
            return Err("Temperature must be a finite number".into());
        }
        self.record_device_write(index, &format!("{celsius}"), SENSOR_ADDRESS)
    }

    fn group_index(&self, address: &str) -> Result<usize, String> {
        let parsed = parse_group_address(address).map_err(|error| error.to_string())?;
        self.groups
            .iter()
            .position(|group| group.address_raw == parsed.raw())
            .ok_or_else(|| format!("No demo group object exists at {address}"))
    }

    fn normalized_value(prepared: &PreparedOperation) -> Result<String, String> {
        let selected = prepared
            .dpt
            .ok_or_else(|| "The demo write did not resolve a DPT".to_owned())?;
        let data = prepared
            .frame
            .tpdu()
            .and_then(|tpdu| tpdu.apdu().cloned())
            .ok_or_else(|| "Could not decode the prepared demo telegram".to_owned())?
            .data;
        knx_rs_core::dpt::decode(selected, &data)
            .map(|value| value.to_string())
            .map_err(|error| error.to_string())
    }

    fn typed_payload(group: &DemoGroup, value: &str, response: bool) -> Result<Vec<u8>, String> {
        let prepared = prepare(
            OperationRequest::TypedWrite {
                address_raw: group.address_raw,
                dpt: Some(group.dpt.clone()),
                value: value.to_owned(),
            },
            Some(&group.ets_group()),
        )
        .map_err(|error| error.to_string())?;
        let data = prepared
            .frame
            .tpdu()
            .and_then(|tpdu| tpdu.apdu().cloned())
            .ok_or_else(|| "Could not decode the prepared demo value".to_owned())?
            .data;
        let dpt = parse_dpt(&group.dpt).map_err(|error| error.to_string())?;
        let payload =
            GroupValuePayload::from_dpt_encoded(dpt, &data).map_err(|error| error.to_string())?;
        let apdu = if response {
            GroupValueApdu::Response(payload)
        } else {
            GroupValueApdu::Write(payload)
        };
        apdu.try_to_bytes(0).map_err(|error| error.to_string())
    }

    fn record_prepared(
        &mut self,
        index: usize,
        prepared: &PreparedOperation,
        direction: &str,
        service: &str,
        source: u16,
        value: &str,
    ) -> Result<(), String> {
        let code = if direction == "received" {
            MessageCode::LDataInd
        } else {
            MessageCode::LDataReq
        };
        self.record_payload(DemoTelegram {
            group_index: index,
            payload: prepared.frame.payload(),
            direction,
            service,
            source,
            value: Some(value.to_owned()),
            message_code: code,
        })
    }

    fn record_device_write(
        &mut self,
        index: usize,
        value: &str,
        source: u16,
    ) -> Result<(), String> {
        let group = &self.groups[index];
        let prepared = prepare(
            OperationRequest::TypedWrite {
                address_raw: group.address_raw,
                dpt: Some(group.dpt.clone()),
                value: value.to_owned(),
            },
            Some(&group.ets_group()),
        )
        .map_err(|error| error.to_string())?;
        let normalized = Self::normalized_value(&prepared)?;
        self.record_prepared(index, &prepared, "received", "Write", source, &normalized)?;
        self.groups[index].value = normalized;
        Ok(())
    }

    fn record_payload(&mut self, telegram: DemoTelegram<'_>) -> Result<(), String> {
        let group = &self.groups[telegram.group_index];
        let source_address = IndividualAddress::from_raw(telegram.source);
        let frame = CemiFrame::try_new_l_data(
            telegram.message_code,
            source_address,
            DestinationAddress::Group(GroupAddress::from_raw(group.address_raw)),
            Priority::Low,
            telegram.payload,
        )
        .map_err(|error| error.to_string())?;
        let raw_cemi = hex(frame.as_bytes());
        let row = DisplayCapture {
            id: Some(self.next_id),
            timestamp_ms: unix_now_ms(),
            direction: telegram.direction.to_owned(),
            source: source_address.to_string(),
            destination: group.address.clone(),
            service: telegram.service.to_owned(),
            label: Some(group.name.clone()),
            dpts: vec![group.dpt.clone()],
            value: telegram.value,
            raw_cemi,
        };
        self.next_id = self.next_id.saturating_add(1);
        self.rows.push(row);
        if self.rows.len() > HISTORY_LIMIT {
            self.rows.drain(..self.rows.len() - HISTORY_LIMIT);
        }
        Ok(())
    }
}

fn parse_bool_value(value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "1" => Ok(true),
        "false" | "off" | "0" => Ok(false),
        _ => Err(format!("Invalid DPT 1.001 light value: {value}")),
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        encoded.push(char::from(DIGITS[usize::from(*byte >> 4)]));
        encoded.push(char::from(DIGITS[usize::from(*byte & 0x0f)]));
    }
    encoded
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use knx_rs_core::message::ApduType;

    use super::*;

    fn decoded_frame(row: &DisplayCapture) -> CemiFrame {
        let bytes = row
            .raw_cemi
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| {
                let pair = std::str::from_utf8(pair).expect("synthetic frame uses ASCII hex");
                u8::from_str_radix(pair, 16).expect("synthetic frame uses valid hex")
            })
            .collect::<Vec<_>>();
        CemiFrame::parse(&bytes).expect("simulated rows contain valid cEMI")
    }

    #[test]
    fn starts_with_named_groups_and_valid_sensor_telegrams() {
        let model = DemoModel::new();
        assert_eq!(model.groups().len(), 5);
        assert_eq!(model.groups()[0].address, "1/0/1");
        assert_eq!(model.groups()[0].dpt, "DPT-1-1");
        assert_eq!(model.groups()[4].kind, DemoKind::Temperature);
        assert_eq!(model.rows().len(), 5);
        for row in model.rows() {
            assert!(row.id.is_some());
            assert!(row.label.is_some());
            let frame = decoded_frame(row);
            assert_eq!(
                frame
                    .tpdu()
                    .and_then(|tpdu| tpdu.apdu().map(|apdu| apdu.apdu_type)),
                Some(ApduType::GroupValueWrite)
            );
        }
    }

    #[test]
    fn typed_interactions_update_only_demo_state_and_emit_encoded_rows() {
        let mut model = DemoModel::new();
        assert!(model.toggle_light("1/0/1").unwrap());
        assert_eq!(model.groups()[0].value, "true");
        model.set_blind("1/1/1", 62.0).unwrap();
        let blind_position = model.groups()[2].value.parse::<f64>().unwrap();
        assert!((blind_position - 62.0).abs() < 0.05);
        model.set_temperature("1/2/1", 22.25).unwrap();
        let temperature = model.groups()[4].value.parse::<f64>().unwrap();
        assert!((temperature - 22.25).abs() < 0.02);

        let row = model.rows().last().unwrap();
        assert_eq!(row.destination, "1/2/1");
        assert_eq!(row.dpts, ["DPT-9-1"]);
        let row_value = row.value.as_deref().unwrap().parse::<f64>().unwrap();
        assert!((row_value - 22.25).abs() < 0.02);
        assert_eq!(
            decoded_frame(row)
                .tpdu()
                .and_then(|tpdu| tpdu.apdu().map(|apdu| apdu.apdu_type)),
            Some(ApduType::GroupValueWrite)
        );
    }

    #[test]
    fn read_emits_request_and_matching_typed_response() {
        let mut model = DemoModel::new();
        let before = model.rows().len();
        assert_eq!(model.read("1/2/1").unwrap(), "21.5");
        assert_eq!(model.rows().len(), before + 2);
        let request = &model.rows()[before];
        let response = &model.rows()[before + 1];
        assert_eq!(request.service, "Read");
        assert_eq!(response.service, "Response");
        assert_eq!(response.value.as_deref(), Some("21.5"));
        assert_eq!(
            decoded_frame(request)
                .tpdu()
                .and_then(|tpdu| tpdu.apdu().map(|apdu| apdu.apdu_type)),
            Some(ApduType::GroupValueRead)
        );
        assert_eq!(
            decoded_frame(response)
                .tpdu()
                .and_then(|tpdu| tpdu.apdu().map(|apdu| apdu.apdu_type)),
            Some(ApduType::GroupValueResponse)
        );
    }

    #[test]
    fn invalid_or_non_demo_operations_leave_state_and_history_unchanged() {
        let mut model = DemoModel::new();
        let initial_value = model.groups()[0].value.clone();
        let initial_rows = model.rows().len();
        assert!(model.write("1/0/1", "9.001", "24").is_err());
        assert!(model.write("1/7/255", "1.001", "true").is_err());
        assert!(model.set_blind("1/1/1", 101.0).is_err());
        assert_eq!(model.groups()[0].value, initial_value);
        assert_eq!(model.rows().len(), initial_rows);
    }

    #[test]
    fn tick_emits_only_a_temperature_sensor_write_when_due() {
        let mut model = DemoModel::new();
        let initial_rows = model.rows().len();
        model.next_tick = Instant::now();
        model.tick();
        assert_eq!(model.rows().len(), initial_rows + 1);
        assert_eq!(model.rows().last().unwrap().destination, "1/2/1");
        assert_eq!(model.rows().last().unwrap().direction, "received");
        assert_eq!(model.groups()[4].value, "21.6");
    }
}

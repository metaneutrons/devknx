// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

use super::{ConnectionMode, GatewayInfo, Instant, MonitorApp, WireState, egui, warning_color};

#[derive(Default)]
pub(super) struct Recovery {
    live: bool,
    lost: Option<Instant>,
    retry: Option<Instant>,
    gap: Option<u64>,
}

impl Recovery {
    pub(super) fn observe(&mut self, state: &WireState) {
        if matches!(state, WireState::Connected { .. }) {
            self.live = true;
            self.retry = None;
            if let Some(start) = self.lost.take() {
                self.gap = Some(start.elapsed().as_secs().max(1));
            }
        } else {
            if self.live {
                self.lost.get_or_insert_with(Instant::now);
            }
            self.retry = match state {
                WireState::WaitingRetry { delay_ms, .. } => {
                    Instant::now().checked_add(std::time::Duration::from_millis(*delay_ms))
                }
                _ => None,
            };
        }
    }

    pub(super) const fn interrupted(&self) -> bool {
        self.lost.is_some()
    }
}

pub(super) fn advice(error: &str) -> &'static str {
    let e = error.to_ascii_lowercase();
    if e.contains("storage") || e.contains("database") || e.contains("disk") {
        "Check free disk space and write access to the capture folder."
    } else if e.contains("no more connections")
        || e.contains("0x24")
        || e.contains("busy")
        || e.contains("no free")
    {
        "Check the gateway’s tunnel slots. Close an unused connection in ETS or another monitor."
    } else if e.contains("route") || e.contains("unreachable") || e.contains("network") {
        "Check the local network and VPN routing. Make sure the gateway IP is reachable."
    } else if e.contains("permission") || e.contains("denied") {
        "Check local network permissions and firewall rules for devknx."
    } else if e.contains("daemon") || e.contains("ipc") || e.contains("owner") {
        "Check that the capture service is running. Connect to restart a missing session."
    } else {
        "Check gateway power, IP address and UDP port. Search again if its address changed."
    }
}

fn gateway_title(g: &GatewayInfo) -> String {
    let a = g.individual_address;
    let name = g.name.trim();
    let name = if name.is_empty() { "KNX gateway" } else { name };
    format!(
        "{name}  ·  {}.{}.{}  ·  {}",
        a >> 12,
        (a >> 8) & 15,
        a & 255,
        g.address
    )
}

impl MonitorApp {
    pub(super) fn gateways_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_gateways;
        let mut chosen = None;
        let mut refresh = false;
        let mut manual = false;
        let busy = self.gateway_receiver.is_some();
        egui::Window::new("Find a KNX gateway")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(450.0)
            .resizable(false)
            .show(ctx, |ui| {
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Searching the local network…");
                    });
                } else if self.gateways.is_empty() {
                    ui.strong("No gateway replied");
                    ui.label(
                        "Check the gateway’s network. VPNs and guest Wi-Fi may block discovery.",
                    );
                    if let Some(reason) = &self.discovery_error {
                        ui.label(advice(reason));
                        ui.collapsing("Technical details", |ui| {
                            ui.label(reason);
                        });
                    }
                } else {
                    ui.label("Select a gateway to review the connection settings.");
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() * 0.45).max(70.0))
                        .show(ui, |ui| {
                            for gateway in &self.gateways {
                                let mut label = gateway_title(gateway);
                                if self.settings.address == gateway.address.ip().to_string()
                                    && self.settings.port == gateway.address.port()
                                {
                                    label.push_str("  ·  Saved");
                                }
                                if ui.button(label).clicked() {
                                    chosen = Some(gateway.address);
                                }
                            }
                        });
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    refresh = ui
                        .add_enabled(!busy, egui::Button::new("Search again"))
                        .clicked();
                    manual = ui.button("Enter IP address…").clicked();
                });
            });
        self.show_gateways = open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if refresh {
            self.discover();
        }
        if manual || chosen.is_some() {
            if !self.show_settings {
                self.settings_draft = self.settings.clone();
            }
            self.settings_draft.mode = ConnectionMode::Tunnel;
            if let Some(address) = chosen {
                self.settings_draft.address = address.ip().to_string();
                self.settings_draft.port = address.port();
            }
            self.show_gateways = false;
            self.show_settings = true;
        }
    }

    pub(super) fn recovery_bar(&mut self, ui: &mut egui::Ui) {
        if self.offline_capture {
            return;
        }
        if self.connection_receiver.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Updating connection…");
            });
            return;
        }
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let warning = warning_color(ui.visuals().dark_mode);
        let mut find = false;
        let mut reconnect = false;
        match &model.state {
            WireState::WaitingRetry { .. } | WireState::Stopped
                if !model.owner_available || matches!(model.state, WireState::Stopped) =>
            {
                if !self.recovery.interrupted() && model.rows.is_empty() {
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        warning,
                        "Capture session offline · checking for the service every 2 s",
                    );
                    reconnect = ui
                        .add_enabled(
                            self.settings.endpoint().is_ok(),
                            egui::Button::new("Reconnect"),
                        )
                        .clicked();
                });
            }
            WireState::WaitingRetry { reason, .. } => {
                let left = self.recovery.retry.map_or(0, |deadline| {
                    deadline
                        .saturating_duration_since(Instant::now())
                        .as_millis()
                        .div_ceil(1000)
                });
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(warning, format!("Gateway unavailable · retry in {left} s"));
                    find = ui.button("Find a gateway").clicked();
                });
                ui.label(advice(reason));
                ui.collapsing("Technical details", |ui| {
                    ui.label(reason);
                });
            }
            WireState::Connecting { attempt } => {
                ui.label(format!("Contacting gateway · attempt {attempt}"));
            }
            WireState::StorageFailed { reason } => {
                ui.colored_label(
                    warning,
                    "Recording stopped. Check disk space and folder permissions.",
                );
                ui.label(reason);
            }
            WireState::Connected { .. } => {
                if let Some(seconds) = self.recovery.gap {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "Connection restored after {seconds} s · telegrams may be missing."
                        ));
                        if ui.button("Dismiss").clicked() {
                            self.recovery.gap = None;
                        }
                    });
                }
            }
            _ => {}
        }
        if find {
            self.discover();
        }
        if reconnect {
            self.connect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outage_survives_retries_until_first_connected_state() {
        let mut r = Recovery::default();
        let live = WireState::Connected {
            endpoint: "tunnel://192.0.2.1:3671".into(),
        };
        let wait = WireState::WaitingRetry {
            reason: "timeout".into(),
            delay_ms: 2000,
        };
        r.observe(&wait);
        assert!(!r.interrupted());
        r.observe(&live);
        r.observe(&wait);
        assert!(r.retry.is_some());
        let lost = r.lost;
        r.observe(&WireState::Connecting { attempt: 2 });
        assert_eq!(r.lost, lost);
        r.observe(&live);
        assert!(r.gap.is_some() && !r.interrupted());
    }
    #[test]
    fn discovery_identifies_unnamed_gateways() {
        let g = GatewayInfo {
            address: "192.0.2.1:3671".parse().unwrap(),
            name: String::new(),
            individual_address: 0x12ff,
            raw_body: vec![],
        };
        assert_eq!(
            gateway_title(&g),
            "KNX gateway  ·  1.2.255  ·  192.0.2.1:3671"
        );
        assert!(advice("no route to host").contains("VPN"));
        assert!(advice("0x24").contains("tunnel"));
    }
}

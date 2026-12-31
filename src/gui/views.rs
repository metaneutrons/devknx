// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Fabian Schmieder

use super::{DisplayCapture, MonitorApp, egui, interface};
use crate::{
    demo::{DemoKind, DemoModel},
    history::Search,
    remote::Remote,
};

#[derive(Default)]
pub(super) struct Views {
    pub demo: Option<DemoModel>,
    pub activity: bool,
    pub demo_only: bool,
    pub remote: Option<Remote>,
    pub host: String,
    pub endpoint: String,
    pub filter: String,
    pub search: Option<Search>,
    pub query: String,
    pub icon: Option<egui::TextureHandle>,
    pub selected: Option<DisplayCapture>,
}

fn primary(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add_sized(
        [ui.available_width(), 36.0],
        egui::Button::new(
            egui::RichText::new(label)
                .color(egui::Color32::WHITE)
                .strong(),
        )
        .fill(egui::Color32::from_rgb(0, 105, 205))
        .corner_radius(9.0),
    )
}

impl MonitorApp {
    pub(super) fn welcome(&mut self, ui: &mut egui::Ui) {
        let width = (ui.available_width() - 50.0).clamp(240.0, 368.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(((ui.available_height() - 454.0) * 0.43).max(10.0));
            ui.vertical_centered(|ui| {
                if self.views.icon.is_none()
                    && let Ok(image) = image::load_from_memory(include_bytes!(
                        "../../resources/png/devknx-256.png"
                    ))
                {
                    let rgba = image.into_rgba8();
                    self.views.icon = Some(ui.ctx().load_texture(
                        "devknx",
                        egui::ColorImage::from_rgba_unmultiplied([256, 256], rgba.as_raw()),
                        egui::TextureOptions::LINEAR,
                    ));
                }
                if let Some(icon) = &self.views.icon {
                    ui.add(egui::Image::new(icon).fit_to_exact_size(egui::vec2(88.0, 88.0)));
                }
                ui.heading(egui::RichText::new("devknx").size(26.0).strong());
                ui.label("Watch your building’s KNX traffic in real time.");
                ui.add_space(16.0);
                egui::Frame::group(ui.style())
                    .corner_radius(16.0)
                    .inner_margin(18.0)
                    .fill(ui.visuals().faint_bg_color)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.with_layout(
                            egui::Layout::top_down_justified(egui::Align::Center),
                            |ui| {
                                if self.settings.endpoint().is_ok()
                                    && self.connection_receiver.is_none()
                                    && ui
                                        .button(format!("Reconnect · {}", self.settings.address))
                                        .clicked()
                                {
                                    self.connect();
                                }
                                if primary(ui, "Find a gateway").clicked() {
                                    self.discover();
                                }
                                if ui.button("Enter connection details…").clicked() {
                                    self.settings_draft = self.settings.clone();
                                    self.show_settings = true;
                                }
                                if ui.button("Open a saved capture…").clicked() {
                                    self.open_capture_dialog();
                                }
                                ui.add_space(5.0);
                                ui.separator();
                                ui.add_space(5.0);
                                if ui.button("Explore the demo home").clicked() {
                                    self.start_demo();
                                }
                                ui.label("Try lights, blinds and temperature offline.");
                                ui.add_space(4.0);
                                egui::CollapsingHeader::new("Remote monitor over SSH").show(
                                    ui,
                                    |ui| {
                                        self.remote_form(ui);
                                    },
                                );
                                if ui.link("REST settings…").clicked() {
                                    self.show_rest = true;
                                    self.refresh_rest_status();
                                }
                            },
                        );
                    });
                if let Ok(previous) = devknx::paths::legacy_database()
                    && previous.exists()
                    && self.primary_database.as_deref() != Some(previous.as_path())
                    && ui.link("Open previous capture…").clicked()
                {
                    self.attach(&previous, true);
                }
            });
        });
    }

    pub(super) fn remote_form(&mut self, ui: &mut egui::Ui) {
        ui.label("SSH host");
        ui.add(
            egui::TextEdit::singleline(&mut self.views.host).hint_text("user@host or SSH alias"),
        );
        ui.label("Active session on that host");
        ui.add(
            egui::TextEdit::singleline(&mut self.views.endpoint)
                .hint_text("tunnel://192.168.1.10:3671"),
        );
        ui.weak("Read only. Uses your SSH keys and known hosts.");
        if ui.button("Watch live traffic").clicked() {
            match Remote::open(self.views.host.trim(), self.views.endpoint.trim()) {
                Ok(remote) => {
                    self.reset_capture_tools();
                    self.views.remote = Some(remote);
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub(super) fn start_demo(&mut self) {
        self.reset_capture_tools();
        self.views.demo = Some(DemoModel::new());
        self.error = None;
    }

    pub(super) fn secondary_view(&mut self, ui: &mut egui::Ui) {
        let demo = self.views.demo.is_some();
        let mut close = false;
        egui::Panel::top("viewer-header").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                close = ui
                    .button(if self.views.demo_only {
                        "Close demo"
                    } else {
                        "Back"
                    })
                    .clicked();
                if demo {
                    ui.heading("Demo home");
                    ui.weak("Simulation · No messages reach your building");
                }
                if let Some(remote) = &mut self.views.remote {
                    remote_status(ui, remote);
                }
            });
        });
        if close {
            if self.views.demo_only {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            self.views.demo = None;
            self.views.remote = None;
            self.views.filter.clear();
            self.views.selected = None;
            self.error = None;
            return;
        }
        if let Some(home) = &mut self.views.demo {
            home.tick();
            egui::Panel::left("rooms")
                .exact_size(248.0)
                .resizable(false)
                .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(14.0))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.strong("Devices");
                        ui.add_space(6.0);
                        if let Err(error) = controls(ui, home) {
                            self.error = Some(error);
                        }
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).inner_margin(14.0))
            .show(ui, |ui| {
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Live telegrams");
                    let id = egui::Id::unique("viewer-filter");
                    if super::platform::take(super::MenuAction::FocusFilter)
                        || ui.input(super::filter_shortcut_pressed)
                    {
                        super::focus_text_field(ui.ctx(), id, &self.views.filter);
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.views.filter)
                            .id(id)
                            .hint_text("Filter by room, address or value"),
                    );
                });
                ui.add_space(8.0);
                let rows = self.views.demo.as_ref().map_or_else(
                    || {
                        self.views
                            .remote
                            .as_ref()
                            .map_or(&[][..], |r| r.rows.as_slice())
                    },
                    DemoModel::rows,
                );
                if self.views.selected.is_some()
                    && (ui.small_button("Close details").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape)))
                {
                    self.views.selected = None;
                }
                if let Some(row) = &self.views.selected {
                    details(ui, row);
                }
                let visible: Vec<_> = rows
                    .iter()
                    .rev()
                    .filter(|r| r.matches(&self.views.filter))
                    .collect();
                egui::ScrollArea::vertical().show_rows(ui, 49.0, visible.len(), |ui, range| {
                    for &row in &visible[range] {
                        if summary(ui, row).clicked() {
                            self.views.selected = Some(row.clone());
                        }
                    }
                });
            });
    }

    pub(super) fn open_search(&mut self, writes: bool) {
        if let Some(model) = &self.model {
            self.preview = None;
            self.show_write = false;
            self.views.query = if writes {
                String::new()
            } else {
                model.filter.clone()
            };
            let mut search = Search::default();
            search.start(&model.database, &self.views.query, writes);
            self.views.search = Some(search);
            self.views.selected = None;
        }
    }

    pub(super) fn search_window(&mut self, ctx: &egui::Context) {
        let Some(search) = self.views.search.as_mut() else {
            return;
        };
        let Some(model) = self.model.as_ref() else {
            self.views.search = None;
            return;
        };
        search.poll();
        let mut open = true;
        let mut edit = None;
        let writes = search.writes;
        egui::Window::new(if writes {
            "Sent writes"
        } else {
            "Search all telegrams"
        })
        .open(&mut open)
        .default_width(650.0)
        .vscroll(true)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.views.query)
                        .hint_text("Address, group, value or DPT")
                        .desired_width(300.0),
                );
                if ui.button("Search").clicked()
                    || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    search.start(&model.database, &self.views.query, writes);
                    self.views.selected = None;
                }
                if ui
                    .add_enabled(search.has_more(), egui::Button::new("Older matches"))
                    .clicked()
                {
                    search.more(&model.database);
                    self.views.selected = None;
                }
            });
            ui.weak(&search.status);
            egui::ScrollArea::vertical()
                .max_height(310.0)
                .show(ui, |ui| {
                    for row in &search.rows {
                        if summary(ui, row).clicked() {
                            self.views.selected = Some(row.clone());
                        }
                    }
                });
            if let Some(row) = &self.views.selected {
                details(ui, row);
                if writes
                    && !self.offline_capture
                    && row.value.is_some()
                    && row.dpts.len() == 1
                    && ui.button("Edit and preview…").clicked()
                {
                    edit = Some(row.clone());
                }
            }
        });
        if let Some(row) = edit {
            self.write_address = row.destination;
            self.write_dpt = row.dpts[0].clone();
            self.write_value = row.value.unwrap_or_default();
            self.preview = None;
            self.show_write = true;
            open = false;
        }
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.views.search = None;
            self.views.selected = None;
        }
    }
}

fn remote_status(ui: &mut egui::Ui, remote: &mut Remote) {
    remote.poll();
    ui.heading(format!("{} · Read only", remote.host));
    ui.label(&remote.status);
    if let Some(at) = remote.retry {
        let left = at
            .saturating_duration_since(std::time::Instant::now())
            .as_millis()
            .div_ceil(1000);
        ui.label(format!("Retry in {left} s"));
        if ui.button("Stop retrying").clicked() {
            remote.retry = None;
        }
    }
    if remote.ended && ui.button("Reconnect").clicked() {
        remote.reconnect();
    }
    if remote.gap {
        ui.label("Live stream interrupted · some telegrams may be missing.");
        if ui.button("Dismiss").clicked() {
            remote.gap = false;
        }
    }
}

fn details(ui: &mut egui::Ui, row: &DisplayCapture) {
    ui.separator();
    ui.strong(format!(
        "{}   ·   {}",
        row.label.as_deref().unwrap_or(&row.destination),
        row.value_text()
    ));
    ui.label(format!(
        "{} → {}   ·   {}   ·   DPT {}",
        row.source,
        row.destination,
        row.service,
        row.dpt_text()
    ));
    ui.monospace(&row.raw_cemi);
    ui.separator();
}

pub(super) fn summary(ui: &mut egui::Ui, row: &DisplayCapture) -> egui::Response {
    let time = chrono::DateTime::from_timestamp_millis(
        i64::try_from(row.timestamp_ms).unwrap_or_default(),
    )
    .map_or_else(
        || interface::format_time(row.timestamp_ms),
        |d| {
            d.with_timezone(&chrono::Local)
                .format("%d %b %H:%M:%S")
                .to_string()
        },
    );
    let value = match (row.dpt_text().as_ref(), row.value.as_deref()) {
        ("1.001", Some("true")) => "On".to_owned(),
        ("1.001", Some("false")) => "Off".to_owned(),
        ("5.001", Some(v)) if row.service != "Read" => v
            .parse::<f64>()
            .map_or_else(|_| v.to_owned(), |v| format!("{v:.1}%")),
        ("9.001", Some(v)) if row.service != "Read" => v
            .parse::<f64>()
            .map_or_else(|_| v.to_owned(), |v| format!("{v:.1} °C")),
        _ => row.value_text().into_owned(),
    };
    let title = row.label.as_deref().unwrap_or(&row.destination);
    let subtitle = format!(
        "{time}   ·   {}   ·   {}   ·   {}",
        row.destination,
        row.service,
        row.dpt_text()
    );
    let width = ui.available_width();
    let response = ui.add_sized(
        [width, 49.0],
        egui::Button::new("").frame_when_inactive(false),
    );
    let rect = response.rect.shrink2(egui::vec2(8.0, 3.0));
    let painter = ui.painter_at(rect);
    let accent = if ui.visuals().dark_mode {
        egui::Color32::from_rgb(93, 220, 192)
    } else {
        egui::Color32::from_rgb(0, 104, 96)
    };
    let split = rect.right() - 100.0;
    painter
        .with_clip_rect(rect.intersect(egui::Rect::from_min_max(
            rect.min,
            egui::pos2(split, rect.bottom()),
        )))
        .text(
            rect.left_top(),
            egui::Align2::LEFT_TOP,
            title,
            egui::FontId::proportional(15.0),
            ui.visuals().strong_text_color(),
        );
    painter
        .with_clip_rect(rect.intersect(egui::Rect::from_min_max(
            egui::pos2(split, rect.top()),
            rect.max,
        )))
        .text(
            rect.right_top(),
            egui::Align2::RIGHT_TOP,
            &value,
            egui::FontId::monospace(14.0),
            accent,
        );
    painter.text(
        rect.left_bottom(),
        egui::Align2::LEFT_BOTTOM,
        &subtitle,
        egui::FontId::monospace(12.0),
        ui.visuals().text_color(),
    );
    ui.painter().hline(
        response.rect.x_range(),
        response.rect.bottom(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("{title}, {value}, {subtitle}"),
        )
    });
    response.on_hover_text(format!("{title} · {value}\n{subtitle}"))
}

fn controls(ui: &mut egui::Ui, home: &mut DemoModel) -> Result<(), String> {
    let mut result = Ok(());
    for i in 0..home.groups().len() {
        let group = &home.groups()[i];
        let address = group.address.clone();
        let value = group.value.clone();
        let name = group.name.clone();
        let kind = group.kind;
        ui.push_id(i, |ui| {
            ui.separator();
            ui.add_space(4.0);
            let label = ui.strong(name).id;
            ui.horizontal(|ui| {
                ui.monospace(&address);
                if ui.small_button("Read").labelled_by(label).clicked() {
                    result = home.read(&address).map(|_| ());
                }
            });
            ui.horizontal_wrapped(|ui| {
                match kind {
                    DemoKind::Light => {
                        let mut on = value == "true";
                        if ui
                            .checkbox(&mut on, if value == "true" { "On" } else { "Off" })
                            .labelled_by(label)
                            .changed()
                        {
                            result = home.toggle_light(&address).map(|_| ());
                        }
                    }
                    DemoKind::Blind => {
                        let mut percent = value.parse::<f64>().unwrap_or_default().round();
                        if ui
                            .add(
                                egui::Slider::new(&mut percent, 0.0..=100.0)
                                    .step_by(1.0)
                                    .suffix("%"),
                            )
                            .labelled_by(label)
                            .changed()
                            && (percent - value.parse::<f64>().unwrap_or_default()).abs() >= 0.5
                        {
                            result = home.set_blind(&address, percent);
                        }
                    }
                    DemoKind::Temperature => {
                        let mut temp = (value.parse::<f64>().unwrap_or(21.0) * 10.0).round() / 10.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut temp, 16.0..=28.0)
                                    .step_by(0.1)
                                    .suffix(" °C"),
                            )
                            .labelled_by(label)
                            .changed()
                            && (temp - value.parse::<f64>().unwrap_or_default()).abs() >= 0.05
                        {
                            result = home.set_temperature(&address, temp);
                        }
                    }
                }
                ui.add_space(4.0);
            });
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drawing_demo_controls_does_not_send_rounded_slider_values() {
        let ctx = egui::Context::default();
        let mut home = DemoModel::new();
        home.set_temperature("1/2/1", 21.6).unwrap();
        let count = home.rows().len();
        for _ in 0..5 {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                controls(ui, &mut home).unwrap();
            })
            .textures_delta
            .clear();
        }
        assert_eq!(home.rows().len(), count);
    }
}

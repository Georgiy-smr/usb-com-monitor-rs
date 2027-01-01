use std::{error::Error, ffi::OsString, path::PathBuf, time::Duration};

use eframe::egui;

use crate::{
    journal::Recording,
    port,
    session::{self, CaptureSession},
};

mod journal_target;
mod setup;
mod theme;
mod traffic;
use journal_target::JournalTarget;
use setup::Setup;
use traffic::Traffic;

pub fn run(program: Option<OsString>) -> Result<(), Box<dyn Error>> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([760.0, 490.0])
            .with_min_inner_size([550.0, 390.0]),
        ..Default::default()
    };
    let (program, setup) = setup::prepare(program);
    let mut app = Monitor {
        program,
        setup,
        administrator: session::is_administrator(),
        status: "Готов к запуску".into(),
        ..Default::default()
    };
    app.refresh();
    let create: eframe::AppCreator<'_> = Box::new(move |context| {
        theme::apply(&context.egui_ctx);
        Ok(Box::new(app))
    });
    Ok(eframe::run_native("USB COM Monitor", options, create)?)
}

#[derive(Default)]
struct Monitor {
    program: Option<OsString>,
    setup: Option<Setup>,
    administrator: bool,
    ports: Vec<String>,
    selected: String,
    session: Option<CaptureSession>,
    stopping: bool,
    closing: bool,
    journal: JournalTarget,
    status: String,
    traffic: Option<Traffic>,
}

impl Monitor {
    fn refresh(&mut self) {
        match port::available() {
            Ok(ports) => {
                if !ports.contains(&self.selected) {
                    self.selected = ports.first().cloned().unwrap_or_default();
                }
                self.ports = ports;
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    fn start(&mut self, journal_path: Option<PathBuf>) {
        let Some(program) = self.program.clone() else {
            return;
        };
        let (traffic, emit) = Traffic::new();
        let recording = journal_path.map(|path| Recording {
            path,
            display_dropped: traffic.dropped.clone(),
        });
        match CaptureSession::start_port(program, self.selected.clone(), recording, emit) {
            Ok(session) => {
                self.session = Some(session);
                self.status = "Сеанс запущен".into();
                self.traffic = Some(traffic);
            }
            Err(error) => self.status = error.to_string(),
        }
    }
}

impl eframe::App for Monitor {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(program) = self.setup.as_mut().and_then(|setup| setup.show(ctx)) {
            self.program = Some(program);
            self.setup = None;
            self.status = "USBPcap установлен. Если установщик запросил перезагрузку, выполните её перед захватом.".into();
            self.refresh();
        }
        if ctx.input(|input| input.viewport().close_requested())
            && let Some(session) = &self.session
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            session.request_close();
            self.stopping = true;
            self.closing = true;
            self.status = "Завершаем захват…".into();
        }
        if self
            .session
            .as_ref()
            .is_some_and(CaptureSession::is_finished)
            && let Some(session) = self.session.take()
        {
            let result = session.wait();
            if self.closing && result.is_ok() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.status =
                result.map_or_else(|error| error.to_string(), |()| "Захват завершён".into());
            self.stopping = false;
            self.closing = false;
        }
        let panel = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BACKGROUND).inner_margin(14));
        panel.show(ctx, |ui| {
            let idle = self.session.is_none();
            ui.heading("Захват");
            if let Some(program) = &self.program {
                ui.weak(format!("USBPcapCMD: {}", program.to_string_lossy()));
            } else if let Some(setup) = &mut self.setup
                && ui.button("Настроить USBPcap").clicked()
            {
                setup.open = true;
            }
            if !self.administrator {
                ui.label("Для захвата запустите монитор от имени администратора.");
            }
            ui.add_enabled_ui(idle, |ui| {
                ui.horizontal(|ui| {
                    ui.label("COM-порт");
                    egui::ComboBox::from_id_salt("capture_port")
                        .selected_text(&self.selected)
                        .show_ui(ui, |ui| {
                            for name in &self.ports {
                                ui.selectable_value(&mut self.selected, name.clone(), name);
                            }
                        });
                    if ui.button("Обновить").clicked() {
                        self.refresh();
                    }
                });
            });
            let journal_path = ui
                .add_enabled_ui(idle, |ui| self.journal.show(ui, frame))
                .inner;
            ui.horizontal(|ui| {
                let ready = idle
                    && self.program.is_some()
                    && self.administrator
                    && !self.selected.is_empty()
                    && journal_path.is_ok();
                let start = if ready {
                    egui::Button::new(
                        egui::RichText::new("Старт")
                            .strong()
                            .color(theme::BACKGROUND),
                    )
                    .fill(theme::ACCENT)
                } else {
                    egui::Button::new("Старт")
                };
                if ui.add_enabled(ready, start).clicked()
                    && let Ok(path) = journal_path
                {
                    self.start(path);
                }
                if ui
                    .add_enabled(!idle && !self.stopping, egui::Button::new("Стоп"))
                    .clicked()
                    && let Some(session) = &self.session
                {
                    session.request_stop();
                    self.stopping = true;
                    self.status = "Останавливаем захват…".into();
                }
            });
            ui.label(&self.status);
            egui::Frame::group(ui.style())
                .fill(theme::TRAFFIC_BACKGROUND)
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    traffic::heading(ui);
                    if let Some(traffic) = &mut self.traffic {
                        traffic.show(ui);
                    } else {
                        ui.weak("Запустите захват, чтобы увидеть трафик.");
                    }
                });
        });
        if self.session.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(session) = self.session.take() {
            session.request_close();
            let _ = session.wait();
        }
    }
}

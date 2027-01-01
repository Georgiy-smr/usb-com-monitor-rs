use std::{error::Error, ffi::OsString, time::Duration};

use eframe::egui;

use crate::{
    journal::Recording,
    port,
    session::{self, CaptureSession},
};

mod setup;
mod traffic;
use setup::Setup;
use traffic::Traffic;

pub fn run(program: Option<OsString>) -> Result<(), Box<dyn Error>> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([760.0, 490.0]),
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
    let create: eframe::AppCreator<'_> = Box::new(move |_| Ok(Box::new(app)));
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
    record: bool,
    journal_path: String,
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

    fn start(&mut self) {
        let Some(program) = self.program.clone() else {
            return;
        };
        let (traffic, emit) = Traffic::new();
        let recording = self.record.then(|| Recording {
            path: self.journal_path.trim().trim_matches('"').into(),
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
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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
        egui::CentralPanel::default().show(ctx, |ui| {
            let idle = self.session.is_none();
            if let Some(program) = &self.program {
                ui.label(format!("USBPcapCMD: {}", program.to_string_lossy()));
            } else if let Some(setup) = &mut self.setup
                && ui.button("Настроить USBPcap").clicked()
            {
                setup.open = true;
            }
            if !self.administrator {
                ui.label("Для захвата запустите монитор от имени администратора.");
            }
            ui.add_enabled_ui(idle, |ui| {
                egui::ComboBox::from_label("COM-порт")
                    .selected_text(&self.selected)
                    .show_ui(ui, |ui| {
                        for name in &self.ports {
                            ui.selectable_value(&mut self.selected, name.clone(), name);
                        }
                    });
                if ui.button("Обновить").clicked() {
                    self.refresh();
                }
                ui.checkbox(&mut self.record, "Записывать журнал");
                if self.record {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.journal_path)
                            .hint_text("Путь к новому файлу .jsonl")
                            .desired_width(f32::INFINITY),
                    );
                }
            });
            let path_ready = !self.record || !self.journal_path.trim().is_empty();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        idle && self.program.is_some()
                            && self.administrator
                            && !self.selected.is_empty()
                            && path_ready,
                        egui::Button::new("Старт"),
                    )
                    .clicked()
                {
                    self.start();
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
            ui.separator();
            ui.label(&self.status);
            ui.separator();
            if let Some(traffic) = &mut self.traffic {
                traffic.show(ui);
            } else {
                ui.label("Запусти захват, чтобы увидеть TX/RX.");
            }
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

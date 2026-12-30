use std::{error::Error, ffi::OsString, time::Duration};

use eframe::egui;

use crate::{port, session::CaptureSession};

pub fn run(program: OsString) -> Result<(), Box<dyn Error>> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([460.0, 245.0]),
        ..Default::default()
    };
    let mut app = Monitor {
        program,
        status: "Готов к запуску".into(),
        ..Default::default()
    };
    app.refresh();
    let create: eframe::AppCreator<'_> = Box::new(move |_| Ok(Box::new(app)));
    Ok(eframe::run_native("USB COM Monitor", options, create)?)
}

#[derive(Default)]
struct Monitor {
    program: OsString,
    ports: Vec<String>,
    selected: String,
    session: Option<CaptureSession>,
    stopping: bool,
    status: String,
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
        match CaptureSession::start_port(self.program.clone(), self.selected.clone(), |_| Ok(())) {
            Ok(session) => {
                self.session = Some(session);
                self.status = "Сеанс запущен".into();
            }
            Err(error) => self.status = error.to_string(),
        }
    }
}

impl eframe::App for Monitor {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self
            .session
            .as_ref()
            .is_some_and(CaptureSession::is_finished)
            && let Some(session) = self.session.take()
        {
            self.status = session
                .wait()
                .map_or_else(|error| error.to_string(), |()| "Захват завершён".into());
            self.stopping = false;
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            let idle = self.session.is_none();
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
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        idle && !self.selected.is_empty(),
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
        });
        if self.session.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(session) = self.session.take() {
            session.request_stop();
            let _ = session.wait();
        }
    }
}

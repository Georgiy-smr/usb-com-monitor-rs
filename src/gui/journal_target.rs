use std::{env, path::PathBuf};

use eframe::egui;

use super::theme;

pub(super) struct JournalTarget {
    enabled: bool,
    folder: Option<PathBuf>,
    name: String,
}

impl Default for JournalTarget {
    fn default() -> Self {
        let folder = env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|parent| parent.to_path_buf()));
        Self {
            enabled: true,
            folder,
            name: String::new(),
        }
    }
}

impl JournalTarget {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        frame: &eframe::Frame,
    ) -> Result<Option<PathBuf>, &'static str> {
        ui.checkbox(&mut self.enabled, "Записывать журнал");
        if self.enabled {
            ui.horizontal(|ui| {
                ui.label("Имя файла");
                ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("capture-01"));
            });
            if ui.add(theme::accent_button("Выбрать папку…")).clicked() {
                let mut dialog = rfd::FileDialog::new()
                    .set_title("Папка для журнала")
                    .set_parent(frame);
                if let Some(folder) = &self.folder {
                    dialog = dialog.set_directory(folder);
                }
                if let Some(folder) = dialog.pick_folder() {
                    self.folder = Some(folder);
                }
            }
        }
        let path = self.destination();
        if self.enabled {
            match &path {
                Ok(Some(file)) => ui.label(format!("Файл журнала: {}", file.display())),
                _ => match &self.folder {
                    Some(folder) => ui.label(format!("Папка журнала: {}", folder.display())),
                    None => ui.label("Папка журнала не выбрана."),
                },
            };
            if let Err(message) = path {
                ui.label(message);
            }
        }
        path
    }

    fn destination(&self) -> Result<Option<PathBuf>, &'static str> {
        if !self.enabled {
            return Ok(None);
        }
        let folder = self.folder.as_ref().ok_or("Выберите папку для журнала.")?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Введите имя файла журнала.");
        }
        let first = name.split('.').next().unwrap_or_default().trim_end();
        let device = first.to_ascii_uppercase();
        let reserved = matches!(
            device.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || device
            .strip_prefix("COM")
            .or_else(|| device.strip_prefix("LPT"))
            .is_some_and(|suffix| {
                matches!(suffix.as_bytes(), [b'1'..=b'9']) || matches!(suffix, "¹" | "²" | "³")
            });
        if name.ends_with('.')
            || reserved
            || name
                .chars()
                .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        {
            return Err("Введите допустимое имя файла Windows без пути.");
        }
        let path = if name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("jsonl"))
        {
            folder.join(name)
        } else {
            folder.join(format!("{name}.jsonl"))
        };
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_recording_enabled_and_the_executable_folder() {
        let mut target = JournalTarget::default();
        let executable = env::current_exe().unwrap();
        assert!(target.enabled);
        assert_eq!(target.folder.as_deref(), executable.parent());
        assert_eq!(target.destination(), Err("Введите имя файла журнала."));
        target.enabled = false;
        assert_eq!(target.destination(), Ok(None));
    }

    #[test]
    fn builds_a_jsonl_path_in_the_chosen_folder() {
        let folder = PathBuf::from(r"E:\USB Monitor");
        let mut target = JournalTarget {
            enabled: true,
            folder: Some(folder.clone()),
            name: "запись".into(),
        };
        assert_eq!(target.destination(), Ok(Some(folder.join("запись.jsonl"))));
        target.name = "capture.JSONL".into();
        assert_eq!(target.destination(), Ok(Some(folder.join("capture.JSONL"))));
    }

    #[test]
    fn rejects_paths_and_reserved_names() {
        let mut target = JournalTarget::default();
        for invalid in [
            r"..\other",
            r"E:\test.jsonl",
            "NUL.jsonl",
            "COM¹",
            "a:b",
            "name.",
        ] {
            target.name = invalid.into();
            assert!(target.destination().is_err(), "{invalid}");
        }
    }
}

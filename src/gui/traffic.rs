use std::{
    collections::VecDeque,
    fmt::Write as _,
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, TrySendError},
    },
};

use eframe::egui;

use super::theme;
use crate::capture::{Direction, Event};

const QUEUE_LIMIT: usize = 256;
const HISTORY_LIMIT: usize = 1024;

pub(super) fn heading(ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.heading("Трафик");
        ui.add_space(10.0);
        direction_arrow(ui, &Direction::Tx);
        ui.weak("Передача");
        direction_arrow(ui, &Direction::Rx);
        ui.weak("Приём");
    });
}

fn direction_arrow(ui: &mut egui::Ui, direction: &Direction) {
    let (shift, color, tooltip) = match direction {
        Direction::Tx => (1.0, theme::ACCENT, "Передача от компьютера к устройству"),
        Direction::Rx => (-1.0, theme::RECEIVE, "Приём от устройства"),
    };
    let size = egui::vec2(22.0, ui.text_style_height(&egui::TextStyle::Monospace));
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let vector = egui::vec2(15.0 * shift, 0.0);
    ui.painter().arrow(
        rect.center() - vector * 0.5,
        vector,
        egui::Stroke::new(1.8_f32, color),
    );
    response.on_hover_text(tooltip);
}

pub(super) struct Traffic {
    pending: Receiver<Event>,
    pub(super) dropped: Arc<AtomicUsize>,
    history: VecDeque<Event>,
}

impl Traffic {
    pub(super) fn new() -> (Self, impl FnMut(Event) -> io::Result<()> + Send + 'static) {
        let (sender, pending) = mpsc::sync_channel(QUEUE_LIMIT);
        let dropped = Arc::new(AtomicUsize::new(0));
        let producer_dropped = Arc::clone(&dropped);
        let emit = move |event| {
            if let Err(TrySendError::Full(_)) = sender.try_send(event) {
                producer_dropped.fetch_add(1, Ordering::Relaxed);
            }
            Ok(())
        };
        (
            Self {
                pending,
                dropped,
                history: VecDeque::new(),
            },
            emit,
        )
    }

    fn drain(&mut self) {
        // Bound each update even if the producer keeps refilling the queue.
        for event in self.pending.try_iter().take(QUEUE_LIMIT) {
            if self.history.len() == HISTORY_LIMIT {
                self.history.pop_front();
            }
            self.history.push_back(event);
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        self.drain();
        ui.weak(format!(
            "В истории: {} / {HISTORY_LIMIT}    Пропущено при отображении: {}",
            self.history.len(),
            self.dropped.load(Ordering::Relaxed)
        ));
        let row_height = ui
            .spacing()
            .interact_size
            .y
            .max(ui.text_style_height(&egui::TextStyle::Monospace));
        egui::ScrollArea::both()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show_rows(ui, row_height, self.history.len(), |ui, rows| {
                for index in rows {
                    let event = &self.history[index];
                    let mut bytes = String::with_capacity(event.bytes.len() * 3);
                    for byte in &event.bytes {
                        let _ = write!(bytes, "{byte:02X} ");
                    }
                    ui.horizontal(|ui| {
                        ui.set_min_height(row_height);
                        direction_arrow(ui, &event.direction);
                        ui.label(
                            egui::RichText::new(format!(
                                "{:>11.3} ms",
                                event.nanos as f64 / 1_000_000.0
                            ))
                            .monospace()
                            .weak(),
                        );
                        ui.add(egui::Label::new(egui::RichText::new(bytes).monospace()).extend());
                    });
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

    #[test]
    fn full_queue_counts_drops_without_blocking_and_accepts_more_after_drain() {
        let (mut traffic, mut emit) = Traffic::new();
        let (complete, finished) = mpsc::channel();
        let producer = thread::spawn(move || {
            for index in 0..QUEUE_LIMIT + 10 {
                emit(event(index)).unwrap();
            }
            complete.send(()).unwrap();
            emit
        });
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut emit = producer.join().unwrap();
        assert_eq!(traffic.dropped.load(Ordering::Relaxed), 10);
        traffic.drain();
        assert_eq!(traffic.history.len(), QUEUE_LIMIT);
        emit(event(QUEUE_LIMIT + 10)).unwrap();
        traffic.drain();
        assert_eq!(
            traffic.history.back().unwrap().nanos,
            (QUEUE_LIMIT + 10) as u128
        );
        assert_eq!(traffic.dropped.load(Ordering::Relaxed), 10);
    }

    #[test]
    fn history_evicts_old_rows_without_counting_them_as_drops() {
        let (mut traffic, mut emit) = Traffic::new();
        for index in 0..HISTORY_LIMIT + 10 {
            emit(event(index)).unwrap();
            traffic.drain();
        }
        assert_eq!(traffic.history.len(), HISTORY_LIMIT);
        assert_eq!(traffic.history.front().unwrap().nanos, 10);
        assert_eq!(
            traffic.history.back().unwrap().nanos,
            (HISTORY_LIMIT + 9) as u128
        );
        assert_eq!(traffic.dropped.load(Ordering::Relaxed), 0);
    }

    fn event(index: usize) -> Event {
        Event {
            capture_unix_us: 0,
            nanos: index as u128,
            direction: Direction::Tx,
            bytes: Vec::new(),
        }
    }
}

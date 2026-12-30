use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, TrySendError},
    },
};

use eframe::egui;

use crate::capture::Event;

const QUEUE_LIMIT: usize = 256;
const HISTORY_LIMIT: usize = 1024;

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
        ui.label(format!(
            "В истории: {} / {HISTORY_LIMIT}    Пропущено при отображении: {}",
            self.history.len(),
            self.dropped.load(Ordering::Relaxed)
        ));
        let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
        egui::ScrollArea::both()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show_rows(ui, row_height, self.history.len(), |ui, rows| {
                for index in rows {
                    let text = egui::RichText::new(self.history[index].to_string()).monospace();
                    ui.add(egui::Label::new(text).extend());
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Direction;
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

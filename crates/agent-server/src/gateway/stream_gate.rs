//! Bounded ingress for one SSE response.
//!
//! `try_data` never waits. Once `capacity` frames are queued, further frames are
//! refused and [`BoundedSseGate::is_overflowed`] stays set. The producer therefore
//! cannot grow memory with a slow reader, and it is not blocked by that reader.

use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::response::sse::Event;
use futures::channel::mpsc::{self, Receiver, Sender};

#[derive(Clone)]
pub struct BoundedSseGate {
    tx: Arc<Mutex<Sender<Result<Event, Infallible>>>>,
    overflow: Arc<AtomicBool>,
}

impl BoundedSseGate {
    pub fn pair(capacity: usize) -> (Self, Receiver<Result<Event, Infallible>>) {
        let capacity = capacity.max(1);
        let (tx, rx) = mpsc::channel(capacity);
        (
            Self {
                tx: Arc::new(Mutex::new(tx)),
                overflow: Arc::new(AtomicBool::new(false)),
            },
            rx,
        )
    }

    pub fn is_overflowed(&self) -> bool {
        self.overflow.load(Ordering::SeqCst)
    }

    /// Clone of the underlying sender for the terminal frames that may wait
    /// until the response is still open. The wait is on this response only.
    pub fn clone_sender(&self) -> Sender<Result<Event, Infallible>> {
        self.tx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Queue one SSE data frame. Returns false when the buffer is full or the
    /// client is gone.
    ///
    /// `futures::channel::mpsc` parks the sender only after the buffer has been
    /// exceeded, so a gate created with `capacity` accepts `capacity + 1`
    /// frames and then refuses the rest. The queue does not grow past that.
    pub fn try_data(&self, data: String) -> bool {
        let mut guard = self
            .tx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.try_send(Ok(Event::default().data(data))) {
            Ok(()) => true,
            Err(_) => {
                self.overflow.store(true, Ordering::SeqCst);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_consumer_does_not_grow_the_buffer() {
        let (gate, _rx) = BoundedSseGate::pair(2);
        assert!(gate.try_data("one".into()));
        assert!(gate.try_data("two".into()));
        assert!(gate.try_data("three".into()));
        assert!(!gate.try_data("four".into()));
        assert!(gate.is_overflowed());
        for index in 0..100 {
            assert!(
                !gate.try_data(format!("extra-{index}")),
                "a full gate must refuse further frames"
            );
        }
        assert!(gate.is_overflowed());
    }

    #[test]
    fn try_data_returns_without_a_waiting_receiver_task() {
        let (gate, _rx) = BoundedSseGate::pair(1);
        assert!(gate.try_data("first".into()));
        assert!(gate.try_data("second".into()));
        assert!(!gate.try_data("dropped".into()));
    }
}

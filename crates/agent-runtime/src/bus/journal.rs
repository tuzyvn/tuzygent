//! Bounded, replayable record of events published on the inter-agent bus.
//!
//! The journal assigns a monotonic sequence, keeps only the newest `capacity`
//! events, and fans them out to subscribers whose queues are also capped.
//! `record` never waits on a consumer: a slow subscriber loses the events that
//! do not fit and is shown a lag marker instead. Those events stay readable
//! through [`EventJournal::replay_after`] until the ring evicts them.

use agent_domain::InterAgentEvent;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

/// Default number of bus events retained for reconnect replay.
pub const DEFAULT_EVENT_JOURNAL_CAPACITY: usize = 1024;

/// One published event plus the sequence a client can resume from.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SequencedEvent {
    pub sequence: u64,
    pub event: InterAgentEvent,
}

/// Events removed from the retained window, or skipped inside a subscriber queue.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReplayGap {
    pub skipped: u64,
    /// Lowest sequence still available. `None` when nothing remains to read.
    pub oldest_available: Option<u64>,
}

/// Result of reading the journal after a client-supplied cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayBatch {
    pub gap: Option<ReplayGap>,
    pub events: Vec<SequencedEvent>,
}

/// Item delivered to a bounded subscriber.
#[derive(Debug, Clone, PartialEq)]
pub enum SubscriberMessage {
    Event(SequencedEvent),
    Lagged {
        skipped: u64,
        oldest_available: Option<u64>,
    },
}

struct Slot {
    queue: Mutex<VecDeque<SubscriberMessage>>,
    capacity: usize,
    notify: Notify,
    closed: AtomicBool,
}

impl Slot {
    fn new(capacity: usize) -> Self {
        Self {
            queue: Mutex::new(VecDeque::with_capacity(capacity)),
            capacity: capacity.max(1),
            notify: Notify::new(),
            closed: AtomicBool::new(false),
        }
    }

    fn lock_queue(&self) -> std::sync::MutexGuard<'_, VecDeque<SubscriberMessage>> {
        self.queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Enqueue `event` without growing past `capacity`.
    ///
    /// When the queue is full the new event is not stored. The last slot becomes
    /// a lag marker (or the existing marker's skip count is increased) so the
    /// consumer observes the loss the next time it reads.
    fn push_event(&self, event: SequencedEvent, oldest_available: Option<u64>) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let mut queue = self.lock_queue();
        if queue.len() < self.capacity {
            queue.push_back(SubscriberMessage::Event(event));
        } else {
            note_lag(&mut queue, 1, oldest_available);
        }
        drop(queue);
        self.notify.notify_one();
    }
}

fn note_lag(queue: &mut VecDeque<SubscriberMessage>, additional: u64, oldest: Option<u64>) {
    if let Some(SubscriberMessage::Lagged {
        skipped,
        oldest_available,
    }) = queue.back_mut()
    {
        *skipped = skipped.saturating_add(additional);
        *oldest_available = oldest;
        return;
    }
    let mut skipped = additional;
    if queue.pop_back().is_some() {
        skipped = skipped.saturating_add(1);
    }
    queue.push_back(SubscriberMessage::Lagged {
        skipped,
        oldest_available: oldest,
    });
}

/// In-memory ring of sequenced bus events and its bounded subscribers.
pub struct EventJournal {
    capacity: usize,
    next_sequence: AtomicU64,
    ring: Mutex<VecDeque<SequencedEvent>>,
    subscribers: Mutex<Vec<(u64, Arc<Slot>)>>,
    next_subscriber: AtomicU64,
    retained: AtomicUsize,
}

impl EventJournal {
    pub fn new(capacity: usize) -> Arc<Self> {
        let capacity = capacity.max(1);
        Arc::new(Self {
            capacity,
            next_sequence: AtomicU64::new(0),
            ring: Mutex::new(VecDeque::with_capacity(capacity.min(4096))),
            subscribers: Mutex::new(Vec::new()),
            next_subscriber: AtomicU64::new(1),
            retained: AtomicUsize::new(0),
        })
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.retained.load(Ordering::SeqCst)
    }

    pub fn oldest_sequence(&self) -> Option<u64> {
        self.ring
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .front()
            .map(|item| item.sequence)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Highest sequence ever assigned. `0` before the first event.
    pub fn latest_sequence(&self) -> u64 {
        self.next_sequence.load(Ordering::SeqCst)
    }

    pub fn subscriber_count(&self) -> usize {
        self.subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    /// Record `event` and wake subscribers. Does not wait for them.
    pub fn record(&self, event: InterAgentEvent) -> u64 {
        let sequence = self.next_sequence.fetch_add(1, Ordering::SeqCst) + 1;
        let sequenced = SequencedEvent { sequence, event };
        let oldest = {
            let mut ring = self
                .ring
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            ring.push_back(sequenced.clone());
            while ring.len() > self.capacity {
                ring.pop_front();
            }
            let oldest = ring.front().map(|item| item.sequence);
            self.retained.store(ring.len(), Ordering::SeqCst);
            oldest
        };
        self.fanout(sequenced, oldest);
        sequence
    }

    /// Events with `sequence > last_sequence`, newest-biased when `limit` is smaller
    /// than the retained tail. A gap is set when the returned range does not start
    /// at `last_sequence + 1`.
    pub fn replay_after(&self, last_sequence: u64, limit: usize) -> ReplayBatch {
        let ring = self
            .ring
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let matching: Vec<SequencedEvent> = ring
            .iter()
            .filter(|item| item.sequence > last_sequence)
            .cloned()
            .collect();
        let limit = limit.max(1);
        let start = matching.len().saturating_sub(limit);
        let events = matching[start..].to_vec();
        let gap = match events.first().map(|item| item.sequence) {
            Some(oldest) if oldest > last_sequence.saturating_add(1) => Some(ReplayGap {
                skipped: oldest - last_sequence - 1,
                oldest_available: Some(oldest),
            }),
            None if self.latest_sequence() > last_sequence => Some(ReplayGap {
                skipped: self.latest_sequence() - last_sequence,
                oldest_available: None,
            }),
            _ => None,
        };
        ReplayBatch { gap, events }
    }

    pub fn subscribe_bounded(self: &Arc<Self>, capacity: usize) -> BoundedSubscription {
        let id = self.next_subscriber.fetch_add(1, Ordering::SeqCst);
        let slot = Arc::new(Slot::new(capacity));
        self.subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((id, Arc::clone(&slot)));
        BoundedSubscription {
            id,
            slot,
            journal: Arc::clone(self),
        }
    }

    fn fanout(&self, event: SequencedEvent, oldest_available: Option<u64>) {
        let subscribers = self
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|(_, slot)| Arc::clone(slot))
            .collect::<Vec<_>>();
        for slot in subscribers {
            slot.push_event(event.clone(), oldest_available);
        }
    }

    fn detach(&self, id: u64) {
        self.subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|(slot_id, _)| *slot_id != id);
    }
}

/// A subscriber whose queue never exceeds the capacity passed to
/// [`EventJournal::subscribe_bounded`].
pub struct BoundedSubscription {
    id: u64,
    slot: Arc<Slot>,
    journal: Arc<EventJournal>,
}

impl BoundedSubscription {
    pub fn queued_len(&self) -> usize {
        self.slot.lock_queue().len()
    }

    pub fn capacity(&self) -> usize {
        self.slot.capacity
    }

    pub fn try_recv(&self) -> Option<SubscriberMessage> {
        self.slot.lock_queue().pop_front()
    }

    pub async fn recv(&self) -> Option<SubscriberMessage> {
        loop {
            let notified = self.slot.notify.notified();
            tokio::pin!(notified);
            if let Some(message) = self.try_recv() {
                return Some(message);
            }
            if self.slot.closed.load(Ordering::SeqCst) {
                return self.try_recv();
            }
            notified.await;
        }
    }
}

impl Drop for BoundedSubscription {
    fn drop(&mut self) {
        self.slot.closed.store(true, Ordering::SeqCst);
        self.slot.notify.notify_one();
        self.journal.detach(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_domain::{AgentId, InterAgentEvent};

    fn sample(kind: &str) -> InterAgentEvent {
        InterAgentEvent::new(
            AgentId::from_str("journal-test"),
            None,
            kind,
            serde_json::json!({ "kind": kind }),
        )
    }

    #[test]
    fn replay_after_returns_events_recorded_with_no_subscriber() {
        let journal = EventJournal::new(16);
        let first = journal.record(sample("a"));
        let second = journal.record(sample("b"));
        let third = journal.record(sample("c"));

        let batch = journal.replay_after(first, 10);

        assert!(batch.gap.is_none());
        assert_eq!(
            batch
                .events
                .iter()
                .map(|item| item.sequence)
                .collect::<Vec<_>>(),
            vec![second, third]
        );
        assert_eq!(batch.events[0].event.event_type, "b");
        assert_eq!(journal.len(), 3);
    }

    #[test]
    fn replay_reports_a_gap_when_the_ring_evicts_old_events() {
        let journal = EventJournal::new(2);
        let first = journal.record(sample("a"));
        let _second = journal.record(sample("b"));
        let third = journal.record(sample("c"));
        let fourth = journal.record(sample("d"));

        assert_eq!(journal.len(), journal.capacity());
        let batch = journal.replay_after(first, 10);
        assert_eq!(
            batch
                .events
                .iter()
                .map(|item| item.sequence)
                .collect::<Vec<_>>(),
            vec![third, fourth]
        );
        let gap = batch.gap.expect("evicted events produce a gap");
        assert_eq!(gap.oldest_available, Some(third));
        assert_eq!(gap.skipped, third - first - 1);
    }

    #[test]
    fn slow_subscriber_stays_bounded_and_observes_lag() {
        let journal = EventJournal::new(64);
        let subscription = journal.subscribe_bounded(2);
        assert_eq!(subscription.capacity(), 2);

        for index in 0..40 {
            journal.record(sample(&format!("event-{index}")));
        }

        assert!(journal.len() <= journal.capacity());
        assert!(subscription.queued_len() <= subscription.capacity());

        let mut saw_lag = false;
        let mut received = 0usize;
        while let Some(message) = subscription.try_recv() {
            received += 1;
            if let SubscriberMessage::Lagged { skipped, .. } = message {
                assert!(skipped > 0);
                saw_lag = true;
            }
        }
        assert!(saw_lag, "a subscriber that does not keep up must see lag");
        assert!(received <= subscription.capacity());

        for index in 0..20 {
            journal.record(sample(&format!("more-{index}")));
        }
        assert!(subscription.queued_len() <= subscription.capacity());
        assert!(journal.len() <= journal.capacity());
        assert_eq!(journal.subscriber_count(), 1);
        drop(subscription);
        assert_eq!(journal.subscriber_count(), 0);
    }

    #[test]
    fn publish_with_no_receiver_is_replayable_until_the_bus_closes() {
        let bus = crate::bus::InterAgentBus::new(4);
        bus.publish(sample("a")).unwrap();
        bus.publish(sample("b")).unwrap();
        let batch = bus.event_journal().replay_after(0, 10);
        assert!(batch.gap.is_none());
        assert_eq!(batch.events.len(), 2);
        assert_eq!(batch.events[0].sequence, 1);
        assert_eq!(batch.events[1].event.event_type, "b");

        bus.close();
        assert!(bus.publish(sample("c")).is_err());
        assert_eq!(bus.event_journal().len(), 2);
        assert_eq!(bus.event_journal().latest_sequence(), 2);
    }

    #[tokio::test]
    async fn bounded_subscriber_receives_events_until_it_falls_behind() {
        let journal = EventJournal::new(8);
        let subscription = journal.subscribe_bounded(4);
        let first = journal.record(sample("one"));
        let received = subscription
            .recv()
            .await
            .expect("the first event fits in the queue");
        match received {
            SubscriberMessage::Event(event) => assert_eq!(event.sequence, first),
            SubscriberMessage::Lagged { .. } => panic!("the first event must not be a lag marker"),
        }
    }
}

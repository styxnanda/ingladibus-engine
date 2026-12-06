//! Discrete-event scheduler (docs/03 §2): a priority queue ordered by `(time, seq)` with
//! lazy cancellation, plus the `Budget` abstraction used by `advance`.

use std::cmp::Ordering;
use std::collections::{BTreeSet, BinaryHeap};

use ie_types::SimTime;
use serde::{Deserialize, Serialize};

/// Handle to a scheduled event, used to cancel it. It is the event's `seq`.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct Token(pub u64);

/// A scheduled event. Ordered by `(time, seq)`; `seq` is unique, so the order is total.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scheduled<E> {
    /// When the event fires.
    pub time: SimTime,
    /// Global insertion counter: breaks ties between events at the same time.
    pub seq: u64,
    /// The payload.
    pub event: E,
}

impl<E> PartialEq for Scheduled<E> {
    fn eq(&self, other: &Self) -> bool {
        (self.time, self.seq) == (other.time, other.seq)
    }
}
impl<E> Eq for Scheduled<E> {}
impl<E> PartialOrd for Scheduled<E> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<E> Ord for Scheduled<E> {
    /// Reversed, so `BinaryHeap` (a max-heap) pops the earliest event first.
    fn cmp(&self, other: &Self) -> Ordering {
        (other.time, other.seq).cmp(&(self.time, self.seq))
    }
}

/// Serializable form of the queue: pending events in pop order plus counters.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueueState<E> {
    /// Pending, non-cancelled events in pop order.
    pub events: Vec<Scheduled<E>>,
    /// The next `seq` to hand out.
    pub next_seq: u64,
}

/// The event queue with lazy cancellation.
#[derive(Clone, Debug)]
pub struct EventQueue<E> {
    heap: BinaryHeap<Scheduled<E>>,
    cancelled: BTreeSet<u64>,
    next_seq: u64,
}

impl<E> Default for EventQueue<E> {
    fn default() -> Self {
        EventQueue {
            heap: BinaryHeap::new(),
            cancelled: BTreeSet::new(),
            next_seq: 0,
        }
    }
}

impl<E> EventQueue<E> {
    /// An empty queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Schedule `event` at `time`. Events at equal times pop in insertion order.
    pub fn schedule(&mut self, time: SimTime, event: E) -> Token {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.heap.push(Scheduled { time, seq, event });
        Token(seq)
    }

    /// Cancel a **pending** event. Cancelling an already-popped token leaves a harmless
    /// stale mark; cancelling twice is a no-op.
    pub fn cancel(&mut self, token: Token) {
        self.cancelled.insert(token.0);
        // Rebuild when stale entries outnumber live ones (deterministic: depends only on counts).
        if self.cancelled.len() > 64 && self.cancelled.len() * 2 > self.heap.len() {
            self.compact();
        }
    }

    fn compact(&mut self) {
        let cancelled = std::mem::take(&mut self.cancelled);
        let old = std::mem::take(&mut self.heap);
        self.heap = old
            .into_iter()
            .filter(|s| !cancelled.contains(&s.seq))
            .collect();
    }

    /// Drop cancelled events sitting at the top of the heap.
    fn skip_cancelled(&mut self) {
        while let Some(top) = self.heap.peek() {
            if self.cancelled.remove(&top.seq) {
                self.heap.pop();
            } else {
                break;
            }
        }
    }

    /// The time of the next live event.
    pub fn peek_time(&mut self) -> Option<SimTime> {
        self.skip_cancelled();
        self.heap.peek().map(|s| s.time)
    }

    /// Pop the next live event (never a cancelled one).
    pub fn pop(&mut self) -> Option<Scheduled<E>> {
        self.skip_cancelled();
        self.heap.pop()
    }

    /// Number of heap entries, including cancelled ones not yet dropped.
    #[must_use]
    pub fn len_with_stale(&self) -> usize {
        self.heap.len()
    }

    /// True if no live event remains.
    pub fn is_empty(&mut self) -> bool {
        self.peek_time().is_none()
    }

    /// The next `seq` to be assigned.
    #[must_use]
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }
}

impl<E: Clone> EventQueue<E> {
    /// Export pending live events in pop order (for snapshots).
    #[must_use]
    pub fn state(&self) -> QueueState<E> {
        let mut events: Vec<Scheduled<E>> = self
            .heap
            .iter()
            .filter(|s| !self.cancelled.contains(&s.seq))
            .cloned()
            .collect();
        events.sort_by_key(|s| (s.time, s.seq));
        QueueState {
            events,
            next_seq: self.next_seq,
        }
    }

    /// Rebuild a queue from [`EventQueue::state`].
    #[must_use]
    pub fn from_state(state: QueueState<E>) -> Self {
        EventQueue {
            heap: state.events.into_iter().collect(),
            cancelled: BTreeSet::new(),
            next_seq: state.next_seq,
        }
    }
}

/// Tells `advance` whether it may keep going between timestamps. The sim never reads a
/// clock itself: the host passes a wall-clock budget, tests and headless runs pass [`Unlimited`].
pub trait Budget {
    /// True when `advance` should return at the next timestamp boundary.
    fn exhausted(&mut self) -> bool;
}

/// A budget that never runs out.
#[derive(Copy, Clone, Default, Debug)]
pub struct Unlimited;

impl Budget for Unlimited {
    fn exhausted(&mut self) -> bool {
        false
    }
}

/// How an `advance` call ended.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum AdvanceResult {
    /// Simulation time reached the requested target.
    ReachedTarget,
    /// The budget ran out first; call `advance` again to continue.
    BudgetExhausted,
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn drain<E>(q: &mut EventQueue<E>) -> Vec<(u64, E)> {
        let mut out = Vec::new();
        while let Some(s) = q.pop() {
            out.push((s.time.0, s.event));
        }
        out
    }

    #[test]
    fn pops_in_time_then_insertion_order() {
        let mut q = EventQueue::new();
        q.schedule(SimTime(5), "c");
        q.schedule(SimTime(1), "a");
        q.schedule(SimTime(5), "d");
        q.schedule(SimTime(3), "b");
        assert_eq!(drain(&mut q), vec![(1, "a"), (3, "b"), (5, "c"), (5, "d")]);
    }

    #[test]
    fn cancelled_events_never_pop() {
        let mut q = EventQueue::new();
        let a = q.schedule(SimTime(1), 'a');
        let _b = q.schedule(SimTime(2), 'b');
        let c = q.schedule(SimTime(3), 'c');
        q.cancel(a);
        q.cancel(c);
        q.cancel(c);
        assert_eq!(q.peek_time(), Some(SimTime(2)));
        assert_eq!(drain(&mut q), vec![(2, 'b')]);
        assert!(q.is_empty());
    }

    #[test]
    fn mass_cancellation_compacts_and_stays_correct() {
        let mut q = EventQueue::new();
        let tokens: Vec<Token> = (0..1000).map(|i| q.schedule(SimTime(i), i)).collect();
        for t in tokens.iter().take(900) {
            q.cancel(*t);
        }
        assert!(q.len_with_stale() < 1000, "heap was compacted");
        let popped: Vec<u64> = drain(&mut q).into_iter().map(|(t, _)| t).collect();
        assert_eq!(popped, (900..1000).collect::<Vec<u64>>());
    }

    #[test]
    fn state_round_trip_keeps_order_and_counter() {
        let mut q = EventQueue::new();
        q.schedule(SimTime(9), 'x');
        let dead = q.schedule(SimTime(2), 'y');
        q.schedule(SimTime(2), 'z');
        q.cancel(dead);
        let mut r = EventQueue::from_state(q.state());
        assert_eq!(r.next_seq(), q.next_seq());
        assert_eq!(drain(&mut r), drain(&mut q));
    }

    proptest! {
        /// Distinct times: any insertion order pops in sorted time order.
        #[test]
        fn any_insertion_order_pops_the_same(times in prop::collection::btree_set(0u64..10_000, 1..200), shuffle_seed in any::<u64>()) {
            let sorted: Vec<u64> = times.iter().copied().collect();
            let mut shuffled = sorted.clone();
            // Deterministic Fisher-Yates driven by a simple LCG, to avoid extra deps.
            let mut state = shuffle_seed | 1;
            for i in (1..shuffled.len()).rev() {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                let j = usize::try_from(state >> 33).unwrap() % (i + 1);
                shuffled.swap(i, j);
            }
            let mut q = EventQueue::new();
            for t in &shuffled { q.schedule(SimTime(*t), *t); }
            let popped: Vec<u64> = drain(&mut q).into_iter().map(|(t, _)| t).collect();
            prop_assert_eq!(popped, sorted);
        }

        /// Random schedule/cancel/pop operations agree with a naive sorted-vector model, and a
        /// cancelled event is never popped.
        #[test]
        fn matches_naive_model(ops in prop::collection::vec((0u8..3, 0u64..50, any::<usize>()), 1..300)) {
            let mut q: EventQueue<u64> = EventQueue::new();
            let mut model: Vec<(u64, u64, u64)> = Vec::new(); // (time, seq, payload)
            let mut tokens: Vec<Token> = Vec::new();
            let mut next = 0u64;
            for (op, time, pick) in ops {
                match op {
                    0 => {
                        let tok = q.schedule(SimTime(time), next);
                        model.push((time, tok.0, next));
                        tokens.push(tok);
                        next += 1;
                    }
                    1 => {
                        if !model.is_empty() {
                            let idx = pick % model.len();
                            let (_, seq, _) = model.remove(idx);
                            q.cancel(Token(seq));
                        }
                    }
                    _ => {
                        model.sort();
                        let expected = if model.is_empty() { None } else { Some(model.remove(0)) };
                        let got = q.pop().map(|s| (s.time.0, s.seq, s.event));
                        prop_assert_eq!(got, expected);
                    }
                }
            }
            model.sort();
            let rest: Vec<(u64, u64, u64)> = std::iter::from_fn(|| q.pop().map(|s| (s.time.0, s.seq, s.event))).collect();
            prop_assert_eq!(rest, model);
        }
    }
}

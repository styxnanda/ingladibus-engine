//! The simulation thread. It owns the world, applies commands, advances time at the chosen
//! speed and publishes an immutable [`ViewSet`] after every step.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, bounded, unbounded};
use ie_protocol::{ClockView, Command, DomainEvent, Speed, View, ViewRequest, ViewSet};
use ie_sim::{AdvanceResult, Simulation};
use ie_types::{DAY, SimTime};

use crate::WallBudget;

/// Storage hooks. The host calls these on the sim thread; the CLI wires in `ie-persist`.
pub trait Persistence: Send {
    /// Record domain events as they happen.
    fn record_events(&mut self, events: &[DomainEvent]);
    /// Record a command that was applied, for the journal.
    fn record_command(&mut self, time: SimTime, command: &Command);
    /// Write a snapshot. Returns a short description of what was written.
    fn save(&mut self, sim: &Simulation) -> Result<String, String>;
    /// Called once when the thread stops: flush everything.
    fn finish(&mut self);
    /// Everything recorded about a person, oldest first (the legend view).
    fn legend(&mut self, _person: ie_types::PersonId) -> Vec<DomainEvent> {
        Vec::new()
    }
}

/// Something the client may want to show that is not part of a view.
#[derive(Clone, Debug)]
pub enum HostEvent {
    /// A domain event from the simulation.
    Domain(DomainEvent),
    /// A message from the host (saved, failed to save...).
    Notice(String),
}

enum Msg {
    Command(Command),
    Subscribe(Vec<ViewRequest>),
}

/// Handle to the running simulation thread.
#[derive(Debug)]
pub struct Host {
    tx: Sender<Msg>,
    views: Arc<ArcSwap<ViewSet>>,
    events: Receiver<HostEvent>,
    join: Option<JoinHandle<Simulation>>,
}

struct Runner {
    sim: Simulation,
    persist: Option<Box<dyn Persistence>>,
    rx: Receiver<Msg>,
    views: Arc<ArcSwap<ViewSet>>,
    events: Sender<HostEvent>,
    subs: Vec<ViewRequest>,
    speed: Speed,
    paused: bool,
    version: u64,
    carry_ticks: f64,
    eff_days_per_sec: u64,
    window_start: Instant,
    window_ticks: u64,
    last_autosave_year: u32,
    autosave_years: u32,
}

impl Runner {
    fn notice(&self, text: String) {
        let _ = self.events.try_send(HostEvent::Notice(text));
    }

    fn publish(&mut self) {
        self.version += 1;
        let cal = &self.sim.content().calendar;
        let now = self.sim.now();
        let clock = ClockView {
            time: now,
            date: cal.date(now),
            speed: self.speed,
            paused: self.paused,
            effective_days_per_second: self.eff_days_per_sec,
        };
        let subs = self.subs.clone();
        let mut views: Vec<(ViewRequest, View)> = Vec::with_capacity(subs.len());
        for r in subs {
            let v = match (&r, self.persist.as_mut()) {
                (ViewRequest::Legend(id), Some(p)) => View::Legend(p.legend(*id)),
                _ => self.sim.build_view(&r),
            };
            views.push((r, v));
        }
        self.views.store(Arc::new(ViewSet {
            version: self.version,
            clock,
            views,
        }));
    }

    fn forward_events(&mut self) {
        let events = self.sim.drain_events();
        if events.is_empty() {
            return;
        }
        if let Some(p) = self.persist.as_mut() {
            p.record_events(&events);
        }
        for e in events {
            // Lossy: a slow client loses log lines, never stalls the simulation.
            let _ = self.events.try_send(HostEvent::Domain(e));
        }
    }

    fn save(&mut self) {
        let msg = match self.persist.as_mut() {
            Some(p) => match p.save(&self.sim) {
                Ok(s) => s,
                Err(e) => format!("save failed: {e}"),
            },
            None => "no save location configured".to_string(),
        };
        self.notice(msg);
    }

    /// Returns false when the thread should stop.
    fn apply(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Subscribe(subs) => {
                self.subs = subs;
                self.publish();
            }
            Msg::Command(cmd) => {
                if let Some(p) = self.persist.as_mut() {
                    p.record_command(self.sim.now(), &cmd);
                }
                match cmd {
                    Command::Pause => self.paused = true,
                    Command::Resume => self.paused = false,
                    Command::SetSpeed(s) => self.speed = s,
                    Command::StepFor(ticks) => {
                        self.paused = true;
                        let target = self.sim.now().saturating_add(ticks);
                        self.sim.advance(target, &mut ie_sim::Unlimited);
                        self.forward_events();
                    }
                    Command::Save => self.save(),
                    Command::Quit => return false,
                    other => {
                        self.sim.apply(&other);
                        self.forward_events();
                    }
                }
                self.publish();
            }
        }
        true
    }

    fn run_slice(&mut self, dt: Duration) {
        if self.sim.awaiting_choice() {
            // The story waits for the player's answer; time does not move.
            self.eff_days_per_sec = 0;
            self.window_start = Instant::now();
            self.window_ticks = 0;
            self.publish();
            return;
        }
        let tpy = self.sim.content().calendar.ticks_per_year();
        let before = self.sim.now();
        let mut budget = WallBudget::new(Duration::from_millis(20));
        let target = match self.speed.days_per_second() {
            Some(dps) => {
                self.carry_ticks += dps as f64 * DAY as f64 * dt.as_secs_f64();
                let whole = self.carry_ticks.floor();
                self.carry_ticks -= whole;
                before.saturating_add(whole as u64)
            }
            None => before.saturating_add(tpy),
        };
        let result = self.sim.advance(target, &mut budget);
        if result == AdvanceResult::BudgetExhausted {
            // Fell behind: do not try to catch up later, or the clock would lurch.
            self.carry_ticks = 0.0;
        }
        self.window_ticks += self.sim.now().saturating_since(before);
        let elapsed = self.window_start.elapsed();
        if elapsed >= Duration::from_millis(500) {
            self.eff_days_per_sec =
                (self.window_ticks as f64 / DAY as f64 / elapsed.as_secs_f64()).round() as u64;
            self.window_start = Instant::now();
            self.window_ticks = 0;
        }
        self.forward_events();
        self.autosave();
        self.publish();
    }

    fn autosave(&mut self) {
        let cal = &self.sim.content().calendar;
        let year = cal.date(self.sim.now()).year;
        if self.autosave_years > 0 && year >= self.last_autosave_year + self.autosave_years {
            self.last_autosave_year = year;
            if self.persist.is_some() {
                self.save();
            }
        }
    }

    fn run(mut self) -> Simulation {
        self.last_autosave_year = self.sim.content().calendar.date(self.sim.now()).year;
        self.publish();
        let mut last = Instant::now();
        loop {
            let wait = if self.paused {
                Duration::from_millis(50)
            } else {
                Duration::from_millis(15)
            };
            match self.rx.recv_timeout(wait) {
                Ok(msg) => {
                    if !self.apply(msg) {
                        break;
                    }
                    // Drain whatever else is queued so commands take effect together.
                    loop {
                        match self.rx.try_recv() {
                            Ok(m) => {
                                if !self.apply(m) {
                                    return self.finish();
                                }
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => return self.finish(),
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let now = Instant::now();
            let dt = now - last;
            last = now;
            if self.paused {
                self.eff_days_per_sec = 0;
                self.window_start = now;
                self.window_ticks = 0;
            } else {
                self.run_slice(dt);
            }
        }
        self.finish()
    }

    fn finish(mut self) -> Simulation {
        if self.persist.is_some() {
            self.save();
        }
        if let Some(p) = self.persist.as_mut() {
            p.finish();
        }
        self.sim
    }
}

impl Host {
    /// Start the simulation thread. It begins paused at x1 and publishes a first view set before
    /// this returns. `autosave_years` of 0 disables autosave.
    #[must_use]
    pub fn spawn(
        sim: Simulation,
        persist: Option<Box<dyn Persistence>>,
        autosave_years: u32,
    ) -> Host {
        let (tx, rx) = unbounded();
        let (etx, erx) = bounded(8192);
        let cal = &sim.content().calendar;
        let now = sim.now();
        let first = ViewSet {
            version: 0,
            clock: ClockView {
                time: now,
                date: cal.date(now),
                speed: Speed::X1,
                paused: true,
                effective_days_per_second: 0,
            },
            views: Vec::new(),
        };
        let views = Arc::new(ArcSwap::from_pointee(first));
        let runner = Runner {
            sim,
            persist,
            rx,
            views: Arc::clone(&views),
            events: etx,
            subs: vec![ViewRequest::Summary],
            speed: Speed::X1,
            paused: true,
            version: 0,
            carry_ticks: 0.0,
            eff_days_per_sec: 0,
            window_start: Instant::now(),
            window_ticks: 0,
            last_autosave_year: 0,
            autosave_years,
        };
        let join = std::thread::Builder::new()
            .name("ie-sim".into())
            .spawn(move || runner.run())
            .ok();
        Host {
            tx,
            views,
            events: erx,
            join,
        }
    }

    /// Send a command. Silently ignored if the thread has stopped.
    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(Msg::Command(cmd));
    }

    /// Replace the set of views to publish.
    pub fn subscribe(&self, requests: Vec<ViewRequest>) {
        let _ = self.tx.send(Msg::Subscribe(requests));
    }

    /// The latest published views. Never blocks.
    #[must_use]
    pub fn views(&self) -> Arc<ViewSet> {
        self.views.load_full()
    }

    /// Events received since the last call.
    pub fn drain_events(&self) -> Vec<HostEvent> {
        self.events.try_iter().collect()
    }

    /// Whether the simulation thread has stopped.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.join.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Ask the thread to stop (saving first) and wait for it. Returns the final world.
    pub fn shutdown(mut self) -> Option<Simulation> {
        self.send(Command::Quit);
        self.join.take().and_then(|j| j.join().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sim() -> Simulation {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs/napoleon");
        Simulation::new(Arc::new(ie_content::load_pack(&dir).unwrap()), 1).unwrap()
    }

    fn wait_for(mut f: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn paused_world_does_not_move_and_running_world_does() {
        let host = Host::spawn(sim(), None, 0);
        let t0 = host.views().clock.time;
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(host.views().clock.time, t0);
        host.send(Command::SetSpeed(Speed::X1000));
        host.send(Command::Resume);
        assert!(wait_for(|| host.views().clock.time > t0));
        let t = Instant::now();
        host.send(Command::Pause);
        assert!(wait_for(|| host.views().clock.paused));
        assert!(
            t.elapsed() < Duration::from_millis(50),
            "pause took {:?}",
            t.elapsed()
        );
        let _ = host.shutdown();
    }

    #[test]
    fn step_advances_exactly_and_subscriptions_are_published() {
        let host = Host::spawn(sim(), None, 0);
        let t0 = host.views().clock.time;
        host.subscribe(vec![ViewRequest::Summary]);
        host.send(Command::StepFor(DAY));
        assert!(wait_for(
            || host.views().clock.time == t0.saturating_add(DAY)
        ));
        assert!(host.views().get(&ViewRequest::Summary).is_some());
        let _ = host.shutdown();
    }
}

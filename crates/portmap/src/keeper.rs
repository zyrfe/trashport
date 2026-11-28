//! A worker thread that holds a mapping: maps, renews before the lease runs
//! out, maps again after a loss, and removes the mapping when stopped.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::schedule::{self, REMAP_AFTER_LOSS};
use crate::{Config, Failure, MapRequest, Mapping, Outcome};

/// What the keeper thread reports, in order.
#[derive(Clone, Debug)]
pub enum Event {
    /// The first answer, and every later change in what friends can reach:
    /// mapped again after a loss, or a new outside address or port.
    Outcome(Outcome),
    /// The lease was renewed; nothing friends see changed.
    Renewed(Mapping),
    /// A renewal failed; the lease has `remaining` left and it will be
    /// tried again soon.
    RenewFailed {
        failure: Failure,
        remaining: Option<Duration>,
    },
    /// The lease ran out without a renewal, so friends can no longer reach
    /// the host. It is asked for again every 30 seconds.
    Lost { port: u16, failure: Failure },
    /// The keeper stopped and removed its mapping, or failed to.
    Removed(Result<(), Failure>),
}

/// Holds a mapping on its own thread. Dropping it removes the mapping and
/// waits for that (bounded by the request timeouts).
pub struct Keeper {
    stop: Option<Sender<()>>,
    events: Receiver<Event>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    /// Starts asking for `request` on a new thread.
    pub fn start(request: MapRequest, config: Config) -> std::io::Result<Self> {
        let (stop_tx, stop_rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("portmap".into())
            .spawn(move || run(request, config, stop_rx, event_tx))?;
        Ok(Self {
            stop: Some(stop_tx),
            events,
            thread: Some(thread),
        })
    }

    /// The next event, without waiting.
    pub fn poll(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// The next event, waiting up to `timeout`.
    pub fn wait(&self, timeout: Duration) -> Option<Event> {
        self.events.recv_timeout(timeout).ok()
    }

    /// Stops, removes the mapping and waits for that. Returns how removing
    /// went, `None` when there was nothing to remove.
    pub fn stop(mut self) -> Option<Result<(), Failure>> {
        self.halt();
        let mut removed = None;
        while let Ok(event) = self.events.try_recv() {
            if let Event::Removed(result) = event {
                removed = Some(result);
            }
        }
        removed
    }

    /// Stops without waiting: the thread removes the mapping by itself.
    /// If the process exits first, the router drops it when the lease ends.
    pub fn close(mut self) {
        self.stop.take();
        self.thread.take();
    }

    fn halt(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.halt();
    }
}

/// Waits `delay`; false when told to stop.
fn sleep(stop: &Receiver<()>, delay: Duration) -> bool {
    match stop.recv_timeout(delay) {
        Err(RecvTimeoutError::Timeout) => true,
        Ok(()) | Err(RecvTimeoutError::Disconnected) => false,
    }
}

fn stopped(stop: &Receiver<()>) -> bool {
    !matches!(stop.try_recv(), Err(TryRecvError::Empty))
}

fn run(request: MapRequest, config: Config, stop: Receiver<()>, events: Sender<Event>) {
    let outcome = crate::map(&request, &config);
    let mut mapping = outcome.mapping().cloned();
    let _ = events.send(Event::Outcome(outcome));
    if stopped(&stop) {
        finish(mapping, &config, &events);
        return;
    }
    // After a first failure there is nothing to hold: the player is told
    // what to fix and can ask again.
    if mapping.is_none() {
        let _ = stop.recv();
        return;
    }
    let mut failures = 0u32;
    loop {
        let delay = match &mapping {
            Some(held) if failures == 0 => {
                schedule::renew_after(held.lease).saturating_sub(held.granted.elapsed())
            }
            Some(held) => schedule::retry_after(held.lease, held.granted.elapsed(), failures),
            None => REMAP_AFTER_LOSS,
        }
        .max(schedule::MIN_DELAY);
        if !sleep(&stop, delay) {
            break;
        }
        match mapping.take() {
            Some(held) => match crate::renew(&held, &config) {
                Ok(renewed) => {
                    failures = 0;
                    let event = if renewed.same_place_as(&held) && renewed.kind() == held.kind() {
                        Event::Renewed(renewed.clone())
                    } else {
                        Event::Outcome(Outcome::from_mapping(renewed.clone()))
                    };
                    mapping = Some(renewed);
                    let _ = events.send(event);
                }
                Err(failure) => {
                    failures += 1;
                    if schedule::expired(held.lease, held.granted.elapsed()) {
                        failures = 0;
                        let _ = events.send(Event::Lost {
                            port: held.request().local_port,
                            failure,
                        });
                        // Keep the old record to remove, in case the router
                        // still has it.
                        let _ = crate::unmap(&held, &config);
                    } else {
                        let _ = events.send(Event::RenewFailed {
                            failure,
                            remaining: held.remaining(),
                        });
                        mapping = Some(held);
                    }
                }
            },
            None => {
                let outcome = crate::map(&request, &config);
                if let Some(found) = outcome.mapping() {
                    mapping = Some(found.clone());
                    let _ = events.send(Event::Outcome(outcome));
                }
            }
        }
    }
    finish(mapping, &config, &events);
}

fn finish(mapping: Option<Mapping>, config: &Config, events: &Sender<Event>) {
    if let Some(mapping) = mapping {
        let _ = events.send(Event::Removed(crate::unmap(&mapping, config)));
    }
}

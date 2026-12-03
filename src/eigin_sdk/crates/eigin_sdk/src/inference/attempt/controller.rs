use super::{AttemptAction, AttemptObservation, ReplacementWork, race::Race};
use crate::clock;
use futures_util::future::select;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Routing {
    switches: u8,
    refreshed: bool,
    reported: bool,
    retry: Option<String>,
    winner: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttemptMode {
    Local,
    Direct,
    Routed,
}

impl AttemptMode {
    pub(crate) fn new(local: bool, routed: bool) -> Self {
        match (local, routed) {
            (true, _) => Self::Local,
            (false, true) => Self::Routed,
            (false, false) => Self::Direct,
        }
    }
}

/// Transient policy for one request, independent of agent turn recovery.
#[derive(uniffi::Object)]
pub struct InferenceAttempts {
    clock: Arc<dyn clock::ExecutionClock>,
    mode: AttemptMode,
    limit: u64,
    starting: String,
    race: Mutex<Race>,
    routing: Mutex<Routing>,
}

#[uniffi::export]
impl InferenceAttempts {
    #[uniffi::constructor]
    pub fn new(local: bool, routed: bool, max_buffered_bytes: u64, starting_model: String) -> Self {
        Self::with_clock(
            AttemptMode::new(local, routed),
            max_buffered_bytes,
            starting_model,
            Arc::new(clock::PlatformClock),
        )
    }
    /// Local dispatch errors propagate from open rather than stream iteration.
    pub fn opens_directly(&self) -> bool {
        self.mode == AttemptMode::Local
    }
    /// Advances one serialized observation. Apply its actions before submitting the next observation.
    pub fn step(&self, observation: AttemptObservation) -> Vec<AttemptAction> {
        if self.mode == AttemptMode::Local {
            return vec![];
        }
        let observation = match observation {
            AttemptObservation::Start { ceiling_ms, .. } if self.mode != AttemptMode::Routed => {
                AttemptObservation::Start {
                    ceiling_ms,
                    hedge_delay_ms: None,
                }
            }
            other => other,
        };
        self.race
            .lock()
            .unwrap()
            .step(observation, self.limit, self.clock.now())
    }
    /// Waits for SDK timer work without changing the race. False after settlement or cancellation.
    pub async fn wait_for_deadline(&self) -> bool {
        loop {
            let (deadline, change) = {
                let mut race = self.race.lock().unwrap();
                if self.mode == AttemptMode::Local || race.finished_waiting() {
                    return false;
                }
                let deadline = race.next_deadline();
                if deadline.is_some_and(|at| at <= self.clock.now()) {
                    return true;
                }
                (deadline, race.deadline_change())
            };
            if let Some(at) = deadline {
                select(change, std::pin::pin!(self.clock.sleep_until(at))).await;
            } else {
                let _ = change.await;
            }
        }
    }
    /// Applies the earliest still-due deadline on the host's serialized observation lane.
    pub fn drain_deadline(&self) -> Vec<AttemptAction> {
        self.race.lock().unwrap().drain(self.clock.now())
    }
    /// Describes one chase. Failed replacement opens retain the original failure attribution (#442).
    pub fn replacement_work(
        &self,
        failed_model: String,
        missing_model: bool,
        cancelled: bool,
    ) -> ReplacementWork {
        let mut r = self.routing.lock().unwrap();
        let refresh =
            !cancelled && (self.mode == AttemptMode::Routed) && missing_model && !r.refreshed;
        r.refreshed |= refresh;
        ReplacementWork {
            record_model: (!cancelled).then_some(failed_model),
            refresh,
            rank: !cancelled && (self.mode == AttemptMode::Routed) && r.switches < 2,
        }
    }
    /// Spends a switch on dispatch, even when the replacement fails to open.
    pub fn claim_switch(&self, chase: u64, from: String, to: String) -> bool {
        let mut r = self.routing.lock().unwrap();
        let mut race = self.race.lock().unwrap();
        if self.mode != AttemptMode::Routed || from == to {
            return false;
        }
        if !race.can_replace(chase) || r.switches >= 2 {
            return false;
        }
        race.arm_dispatch(self.clock.now());
        r.switches += 1;
        true
    }
    /// Retains retry selection separately from the model that produced useful output.
    pub fn replacement_opened(&self, model: String) {
        self.routing.lock().unwrap().retry = Some(model);
    }
    /// Associates the winning candidate with its host model name.
    pub fn selected(&self, model: String) {
        self.routing.lock().unwrap().winner.get_or_insert(model);
    }
    /// The last pre-output failure has already been reported.
    pub fn exhausted(&self) {
        self.routing.lock().unwrap().reported = true;
    }
    pub fn winning_model(&self) -> String {
        self.routing
            .lock()
            .unwrap()
            .winner
            .as_ref()
            .unwrap_or(&self.starting)
            .clone()
    }
    pub fn retry_won(&self) -> bool {
        let r = self.routing.lock().unwrap();
        r.retry.as_ref() == Some(r.winner.as_ref().unwrap_or(&self.starting))
    }
    /// Deduplicates an exhausted failure while retaining cancellations and successes.
    pub fn should_report(&self, failed: bool, observed_content: bool) -> bool {
        !(failed && !observed_content && self.routing.lock().unwrap().reported)
    }
}

#[cfg(feature = "binding-tests")]
#[uniffi::export]
impl InferenceAttempts {
    /// Test fixture barrier for cancelling a wait that registered through the host binding.
    pub fn binding_wait_registered(&self) -> bool {
        self.race.lock().unwrap().wait_registered()
    }
}

impl InferenceAttempts {
    pub(crate) fn with_clock(
        mode: AttemptMode,
        max_buffered_bytes: u64,
        starting_model: String,
        clock: Arc<dyn clock::ExecutionClock>,
    ) -> Self {
        Self {
            clock,
            mode,
            limit: max_buffered_bytes,
            starting: starting_model,
            race: Mutex::default(),
            routing: Mutex::default(),
        }
    }
}

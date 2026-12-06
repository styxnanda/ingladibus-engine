//! Wall-clock budget for `Simulation::advance`. Lives in the host because the sim never
//! reads a clock (docs/03 §6).

use std::time::{Duration, Instant};

use ie_sim::Budget;

/// A budget that runs out after a fixed amount of wall-clock time.
#[derive(Copy, Clone, Debug)]
pub struct WallBudget {
    deadline: Instant,
}

impl WallBudget {
    /// A budget of `limit`, starting now.
    #[must_use]
    pub fn new(limit: Duration) -> Self {
        WallBudget {
            deadline: Instant::now() + limit,
        }
    }
}

impl Budget for WallBudget {
    fn exhausted(&mut self) -> bool {
        Instant::now() >= self.deadline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_budget_is_exhausted_and_long_budget_is_not() {
        assert!(WallBudget::new(Duration::ZERO).exhausted());
        assert!(!WallBudget::new(Duration::from_secs(3600)).exhausted());
    }
}

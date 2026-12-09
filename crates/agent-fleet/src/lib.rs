//! Headless client pool and rate-limited OpenCoder wakeup scheduler for 1,000+ online agents.

pub const DEFAULT_TARGET_ONLINE_AGENTS: usize = 1000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fleet_target_is_1000_plus() {
        assert!(DEFAULT_TARGET_ONLINE_AGENTS >= 1000);
    }
}

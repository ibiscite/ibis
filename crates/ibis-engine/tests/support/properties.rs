use proptest::test_runner::{Config, RngSeed};

/// Keep the generated cases reproducible and the worktree clean on a failure.
pub fn config(cases: u32) -> Config {
    Config {
        cases,
        rng_seed: RngSeed::Fixed(1044),
        failure_persistence: None,
        ..Config::default()
    }
}

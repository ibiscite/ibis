#[cfg(unix)]
#[test]
#[ignore = "subprocess helper; lowers limits only in its own process"]
fn resource_limits_helper() {
    use super::*;
    use nix::sys::resource::{Resource, getrlimit};
    limit_resources().unwrap();
    let (soft, hard) = getrlimit(Resource::RLIMIT_CPU).unwrap();
    assert!(soft <= MAX_CPU_SECONDS && hard <= MAX_CPU_SECONDS);
    assert_eq!(getrlimit(Resource::RLIMIT_CORE).unwrap(), (0, 0));
    #[cfg(target_os = "linux")]
    {
        let (soft, hard) = getrlimit(Resource::RLIMIT_AS).unwrap();
        assert!(soft <= MAX_MEMORY_BYTES && hard <= MAX_MEMORY_BYTES);
    }
}

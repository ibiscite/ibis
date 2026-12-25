//! Whether a part of Ibis that rests until after the first release is offered.
//! Every check in the engine asks here, so a test of a resting part can wake it.
pub(crate) use ibis_core::contract::Resting;
use ibis_core::contract::settings::OnlineService;

#[cfg(test)]
thread_local! {
    static AWAKE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn offered(part: Resting) -> bool {
    #[cfg(test)]
    if awake() {
        return true;
    }
    part.offered()
}

pub(crate) fn service_offered(service: OnlineService) -> bool {
    Resting::of(service).is_none_or(offered)
}

/// Offer every resting part on this test's thread, and on those it starts with
/// [`crate::catalogue::carried`].
#[cfg(test)]
pub(crate) fn wake() {
    set_awake(true);
}

#[cfg(test)]
pub(crate) fn awake() -> bool {
    AWAKE.with(std::cell::Cell::get)
}

#[cfg(test)]
pub(crate) fn set_awake(on: bool) {
    AWAKE.with(|awake| awake.set(on));
}

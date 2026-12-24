//! The person's own Ibis: its folders, the keys it saved, its start at login, its
//! place in Word and Writer, and the installed app. One question decides whether
//! this build may touch any of it.

/// Made by a release run (IBIS_BUNDLE_VERSION, its 14-digit stamp) or by a
/// distributor (IBIS_PACKAGER, its name). `scripts/build_mode.py` reads this
/// line from every finished program.
const BUILD: &str = if is_stamp(option_env!("IBIS_BUNDLE_VERSION")) || is_name(option_env!("IBIS_PACKAGER")) {
    "ibis-build:official"
} else {
    "ibis-build:test"
};

const fn is_stamp(value: Option<&str>) -> bool {
    let Some(value) = value else { return false };
    let digits = value.as_bytes();
    let mut at = 0;
    while at < digits.len() && digits[at].is_ascii_digit() {
        at += 1;
    }
    at == 14 && digits.len() == 14
}

const fn is_name(value: Option<&str>) -> bool {
    matches!(value, Some(value) if !value.trim_ascii().is_empty())
}

/// What a test build says instead of touching the person's own Ibis.
pub const REFUSED: &str = "This is a test build of Ibis, so it does not open your own library. \
    Name a test profile with IBIS_CONFIG_DIR=/full/path, or set IBIS_OWN_LIBRARY=1 to use your own.";

/// Whether this build may touch the person's own Ibis: an official one, or one
/// whose builder asked for it with exactly `IBIS_OWN_LIBRARY=1`.
pub fn may_touch() -> bool {
    std::hint::black_box(BUILD).ends_with(":official") || asked(std::env::var_os("IBIS_OWN_LIBRARY").as_deref())
}

fn asked(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|value| value == "1")
}

/// Says [`REFUSED`] once per process, for whoever started this build in a terminal.
pub fn say_refused() -> &'static str {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| eprintln!("{REFUSED}"));
    REFUSED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_release_stamp_a_distributor_or_exactly_1_opens_the_persons_own_ibis() {
        assert!(is_stamp(Some("20261211120000")));
        for stamp in [
            None,
            Some(""),
            Some("0"),
            Some("nightly"),
            Some("2026121112000"),
            Some("202612111200000"),
        ] {
            assert!(!is_stamp(stamp), "{stamp:?}");
        }
        assert!(is_name(Some("nixpkgs")));
        assert!(!is_name(None) && !is_name(Some("")) && !is_name(Some(" ")));
        assert!(asked(Some("1".as_ref())));
        for value in ["", "0", "1/", "1/.", " 1", "true"] {
            assert!(!asked(Some(value.as_ref())), "{value:?}");
        }
    }
}

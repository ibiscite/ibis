//! The person's own Ibis: its folders, the keys it saved, its start at login, its
//! place in Word and Writer, and the installed app. One question decides whether
//! this build may touch any of it.

/// Made by the release workflow (IBIS_RELEASE_RUN=1) or by a distributor
/// (IBIS_PACKAGER, its name). A version number says nothing: a package that is
/// only tried out has one too. `scripts/build_mode.py` reads this line from
/// every finished program.
const BUILD: &str = build(option_env!("IBIS_RELEASE_RUN"), option_env!("IBIS_PACKAGER"));

const fn build(release_run: Option<&str>, packager: Option<&str>) -> &'static str {
    if matches!(release_run, Some(value) if matches!(value.as_bytes(), b"1")) || is_name(packager) {
        "ibis-build:official"
    } else {
        "ibis-build:test"
    }
}

const fn is_name(value: Option<&str>) -> bool {
    matches!(value, Some(value) if !value.trim_ascii().is_empty())
}

/// What a test build says instead of touching the person's own Ibis.
pub const REFUSED: &str = "This test build cannot use that profile. \
    Set IBIS_CONFIG_DIR to a new folder containing only an empty .ibis-test-profile file, \
    or set IBIS_OWN_LIBRARY=1 to use your own library.";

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
    fn only_a_release_run_a_distributor_or_exactly_1_opens_the_persons_own_ibis() {
        let official = "ibis-build:official";
        assert_eq!(build(Some("1"), None), official);
        assert_eq!(build(None, Some("nixpkgs")), official);
        for (release_run, packager) in [
            (None, None),
            (Some(""), Some(" ")),
            (Some("0"), None),
            (Some("20991231000001"), None),
        ] {
            assert_eq!(
                build(release_run, packager),
                "ibis-build:test",
                "{release_run:?} {packager:?}"
            );
        }
        assert!(!may_touch(), "the tests themselves must be a test build");
        assert!(asked(Some("1".as_ref())));
        for value in ["", "0", "1/", "1/.", " 1", "true"] {
            assert!(!asked(Some(value.as_ref())), "{value:?}");
        }
    }
}

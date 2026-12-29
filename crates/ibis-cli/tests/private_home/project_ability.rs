/// Whichever ability brings references into a project. A test of what lies under
/// it has nothing to look at without one.
pub fn changes_a_project() -> Option<&'static ibis_engine::abilities::Ability> {
    use ibis_engine::abilities::{ALL, Takes};
    ALL.iter()
        .copied()
        .find(|ability| ability.takes == [Takes::Project, Takes::Works])
}

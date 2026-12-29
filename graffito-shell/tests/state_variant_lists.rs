//! The native tests list the fixtures that are a state of a route. A fixture
//! missing there fails them only on an emulator or a simulator; this says it
//! on the host.

use std::collections::BTreeSet;

const ROUTES: usize = 47;
const LISTS: [&str; 2] = [
    "../apple/GraffitoTests/FlowSpecTests.swift",
    "../android/native/app/src/androidTest/java/com/byteapps/graffito/FlowSpec.kt",
];

fn listed(path: &str) -> BTreeSet<String> {
    let text = std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let from = text.split("val stateVariantFixtures").nth(1).or(text.split("let stateVariantFixtures").nth(1));
    let from = from.unwrap_or_else(|| panic!("{path}: no stateVariantFixtures"));
    let end = from.find("\n)").or(from.find("\n]")).unwrap_or_else(|| panic!("{path}: the list has no end"));
    from[..end].split('"').skip(1).step_by(2).map(String::from).collect()
}

#[test]
fn both_native_lists_name_every_state_of_a_route() {
    let states: BTreeSet<&str> =
        graffito_shell::fixture::fixture_names().iter().copied().filter(|n| !n.starts_with("modal-")).collect();
    for path in LISTS {
        let listed = listed(path);
        for name in &listed {
            assert!(states.contains(name.as_str()), "{path}: {name} is no fixture");
        }
        let routes: Vec<_> = states.iter().filter(|n| !listed.contains(**n)).collect();
        assert_eq!(routes.len(), ROUTES, "{path}: a new fixture is a state of a route; add it to stateVariantFixtures. Not listed: {routes:?}");
    }
}

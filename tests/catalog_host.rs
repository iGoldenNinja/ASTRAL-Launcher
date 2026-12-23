// Integration test only, appended to the pinned loader in an isolated build.
// The input is a temporary, digest-verified session created by ASTRAL.
// No live title memory, real world state, network or render device is provided.
#[cfg(test)]
#[test]
fn astral_offline_catalog() {
    let root = std::path::PathBuf::from(std::env::var_os("ASTRAL_TEST_FOLDER").unwrap());
    let mut expected: Vec<_> = std::env::var("ASTRAL_TEST_KEYS").unwrap()
        .split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect();
    expected.sort();
    let found = packages::discover(&root);
    let mut ids = found.all.iter().map(|item| item.id.clone()).collect::<Vec<_>>();
    ids.sort();
    assert_eq!(ids, expected, "package discovery");
    assert_eq!(found.load_order.len(), expected.len(), "manifest and session switches");
    let runtime = OfflineRuntime(load_from_folder(
        &root, 0, 0, 0x6AF783D4, HostServices::noop(), input::InputState::new(), false, |_| Ok(())
    ).unwrap());
    let mut active = runtime.active_mod_ids().iter().map(|s| s.to_string()).collect::<Vec<_>>();
    active.sort();
    eprintln!("Discovered {ids:?}, active {active:?}");
    assert_eq!(active, expected, "native entry point refused the host");
    for frame in 0..120 {
        runtime.tick(frame, false);
    }
    runtime.shutdown();
    eprintln!("PASS ASTRAL offline mod session {active:?}, 120 no-player ticks and shutdown.");
}

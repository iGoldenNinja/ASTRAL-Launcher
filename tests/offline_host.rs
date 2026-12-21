// Test-only sibling for a disposable PengVIn source checkout. No mapped game or title patches.
// Exercise the real loader with one known, hash-checked native trainer and a fixture timestamp.
#[cfg(test)]
#[test]
fn astral_offline_host() {
    let root = std::path::PathBuf::from(std::env::var_os("ASTRAL_TEST_FOLDER").unwrap());
    let service = HostServices::noop;
    assert_eq!(packages::discover(&root).all.len(), 1);
    assert_eq!(packages::discover(&root).all[0].id, "Astral");
    let unsupported = unsafe { load_offline(&root, service()) }.unwrap();
    assert!(unsupported.active_mod_ids().is_empty(), "A title timestamp of 0 must be refused");
    unsupported.shutdown();
    let runtime = OfflineRuntime(load_from_folder(
        &root, 0, 0, 0x6AF783D4, service(), input::InputState::new(), false, |_| Ok(())
    ).unwrap());
    assert_eq!(runtime.active_mod_ids(),["Astral"]);
    for frame in 0..120 {
        runtime.keys(if frame%10==2 {&[0x73]} else {&[]});
        runtime.pad(if frame%10==6 {0x880} else {0});
        runtime.tick(frame, false);
    }
    assert!(runtime.has_overlay(), "the trainer tracks the surface size via its overlay callback");
    assert!(!runtime.0.loaded[0].ctx.draw2d.has_content(), "no drawing without a player");
    runtime.shutdown();
    eprintln!("PASS real PengVIn host. Missing game rejected, fixture timestamp accepted, 120 no-player input ticks and clean shutdown.");
}

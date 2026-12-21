//! ASTRAL builds preserve initial NVAPI discovery for Reflex.
//! Neither the game nor the explicit profile command edits driver settings.
pub(crate) fn apply() {
    let nvapi = crate::reflex::interface().is_ok();
    tracing::info!(nvapi, "ASTRAL_PROFILE_FREE v=1 drs_writes=0");
}

pub fn command() -> i32 {
    eprintln!("Driver profile configuration is disabled in ASTRAL.");
    3
}

#[cfg(test)]
#[test]
fn no_driver_profile_management() {
    assert_eq!(command(), 3);
}

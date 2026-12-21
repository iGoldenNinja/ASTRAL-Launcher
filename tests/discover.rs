//! Offline integration with the exact upstream PengVIn package resolver.
use pengvin_loader::mods::{data_dir, discover_packages, save_enabled_override};
use std::path::PathBuf;
fn main() {
    let root = PathBuf::from(std::env::args_os().nth(1).unwrap());
    let active = discover_packages(&root);
    assert_eq!(active.all.len(), 1);
    assert_eq!(active.load_order, [0]);
    let item = &active.all[0];
    assert_eq!(item.id, "Astral");
    assert_eq!(item.name, "ASTRAL Trainer");
    assert!(!item.default_enabled && item.enabled && !item.network);
    assert_eq!(data_dir(&root,item.library.as_ref().unwrap()).unwrap(),root.join(".pengvin/data/Astral"));
    save_enabled_override(&root, "Astral", false).unwrap();
    assert!(discover_packages(&root).load_order.is_empty());
    save_enabled_override(&root, "Astral", true).unwrap();
    assert_eq!(discover_packages(&root).load_order, [0]);
    println!("upstream PengVIn resolver passed package, library, no network request, data, disable and re-enable");
}

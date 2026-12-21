// Append to the upstream draw2d test module in a temporary source tree ONLY.
// Native game answers below are dummy constants. No title is mapped or executed.
// All focus, scripting context, mod tick, render queues, assets and input are real.
#[test]
fn astral_fixture_surface() {
    use super::super::{input, packages, InitEnv, HostServices, HostApi, OfflineRuntime,
                        Library, ResidentLibrary, RTLD_NOW, RTLD_LOCAL, EntryFn, ENTRY_SYMBOL};
    extern "C" fn fixture_exists(_:u64)->bool {true}
    unsafe extern "C" fn fixture_call(id:u64,_:*const u64,n:usize,out:*mut u64,cap:usize)->bool {
        if n>32 || cap!=16 || out.is_null() {return false;}
        let value = match id {
            0x6471F11FF69D8A77|0xC2AFEF69CD5E1C47|0xD1F0E9882BD42914|0x0430B50DC8065BD9=>1,
            0xE14D40F7F7B2B95D=>0x072B3FF4,
            _=>0,
        };
        unsafe {out.write(value)};
        true
    }
    let folder=PathBuf::from(std::env::var_os("ASTRAL_TEST_FOLDER").unwrap());
    let plan=packages::discover(&folder);
    assert_eq!(plan.load_order.len(),1);
    let package=&plan.all[plan.load_order[0]];
    assert_eq!(package.id,"Astral");
    let path=package.library.as_ref().unwrap();
    let state=input::state().clone();
    state.set_window_focused(true);
    let mut env=InitEnv::new(&folder,0,0,0x6AF783D4,HostServices::noop(),state.clone());
    let library=ResidentLibrary::new(unsafe {Library::open(Some(path),RTLD_NOW|RTLD_LOCAL)}.unwrap());
    let entry=unsafe{*library.0.get::<EntryFn>(ENTRY_SYMBOL).unwrap()};
    let mut fixture:Option<Box<HostApi>>=None;
    let loaded=env.init_with(&package.id,&package.dir,Some(library),|host,cb|{
        let mut standin=Box::new(unsafe{*host});
        standin.natives.exists=fixture_exists;
        standin.natives.invoke=fixture_call;
        let api=fixture.insert(standin);
        if unsafe{entry(&**api,cb)} {Ok(None)} else {Err("trainer refused".into())}
    }).map_err(|e|e.0).unwrap();
    let runtime=OfflineRuntime(env.finish(plan.all,vec![loaded],vec![],false,|_|Ok(())).unwrap());
    let capture=Recorder::default();
    let mut surface=capture.surface();
    assert!(runtime.has_overlay());
    runtime.overlay(&surface);
    runtime.tick(1,true);
    std::thread::sleep(std::time::Duration::from_millis(1520));
    runtime.tick(2,true);
    runtime.keys(&[0x73]);runtime.keys(&[]);runtime.tick(3,true);
    assert!(state.cursor_forced_visible());
    capture.take();
    for (i,(width,height)) in [(1920.,1080.),(3840.,2160.),(3440.,1440.),(1280.,720.)].into_iter().enumerate() {
        surface.width=width;surface.height=height;
        runtime.overlay(&surface);capture.take();
        runtime.tick(4+i as u32,true);
        runtime.overlay(&surface);
        let calls=capture.take();
        assert!(calls.iter().any(|op| matches!(op,Op::Image{h,path,..}
            if path.ends_with("Astral/Night.png") && (h/height-0.10044).abs()<0.0001)), "{calls:?}");
        assert!(calls.contains(&Op::Text("Player".into())));
        assert!(calls.contains(&Op::Text("Settings".into())));
    }
    state.set_pointer_abs(160.,0.3344*surface.height,true);
    assert!(runtime.0.process_mouse(1,(0,0),0));
    runtime.tick(8,true);
    runtime.overlay(&surface);
    let clicked=capture.take();
    assert!(clicked.contains(&Op::Text("Restore health".into())),"{clicked:?}");
    runtime.0.process_mouse(0,(0,0),0);
    state.set_window_focused(false);
    runtime.tick(9,true);
    assert!(!state.cursor_forced_visible());
    runtime.shutdown();
    drop(fixture);
    eprintln!("PASS real PengVIn draw2d and input, native trainer, four pixel sizes, art, F4, Player click, focus release. Fixture player, no title.");
}

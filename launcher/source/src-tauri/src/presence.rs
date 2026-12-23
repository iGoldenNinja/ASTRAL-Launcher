//! Optional local Discord Rich Presence. Only the Play child owns a connection.
use crate::{Launcher, Reply, settings};
use anyhow::{Result, bail, ensure};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs, path::Path, sync::{Arc, Mutex, atomic::{AtomicU8, Ordering}},
    time::Duration,
};
use tauri::{State, async_runtime};
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt}, time::{timeout, sleep}};

const TITLE: &str = "ASTRAL · Grand Theft Auto VI";
const CLIENT: &str = "1580715605613351055";
const IMAGE: &str = "https://cdn.discordapp.com/app-icons/1580715605613351055/bc3841c04a49a1648e83262f6cc1be6e.png?size=512";
const PREF: &str = "discord-presence.txt";
const WAITING:u8=0;
const SHOWN:u8=1;
const PARTIAL:u8=2;
const MAX:usize=1<<20;

#[derive(Clone)]
pub(crate) struct Controller(Arc<Mutex<Inner>>);
struct Inner {
    enabled: bool,
    playing: Option<(u32,u64)>,
    worker: Option<async_runtime::JoinHandle<()>>,
    status: Arc<AtomicU8>,
}
pub(crate) struct Play(Controller,u32);

impl Drop for Play {
    fn drop(&mut self) {
        let mut inner=self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        if inner.playing.map(|g| g.0)==Some(self.1) {
            inner.playing=None;
            inner.refresh();
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Info {enabled:bool, status:&'static str}

impl Inner {
    fn info(&self)->Info {
        let status=if !self.enabled { "off" } else if self.playing.is_none() { "ready" }
        else { match self.status.load(Ordering::Relaxed) {
            SHOWN=>"connected", PARTIAL=>"partial",_=>"waiting"
        }};
        Info{enabled:self.enabled,status}
    }

    fn refresh(&mut self) {
        // Closing this dedicated pipe clears its activity. Never clear another app's activity.
        if let Some(worker)=self.worker.take(){worker.abort();}
        if self.enabled && let Some((pid,start))=self.playing {
            self.status=Arc::new(AtomicU8::new(WAITING));
            self.worker=Some(async_runtime::spawn(connect(pid,start,self.status.clone())));
        }
    }
}
impl Controller {
    pub(crate) fn new(base:&Path)->Self {
        let enabled=fs::read(base.join(PREF)).is_ok_and(|s| s==b"on");
        Self(Arc::new(Mutex::new(Inner{enabled,playing:None, worker:None,status:Arc::default()})))
    }
    pub(crate) fn play(&self,child:&std::process::Child,start:u64)->Play {
        self.start_play(child.id(),start)
    }
    fn start_play(&self,pid:u32,start:u64)->Play {
        let mut inner=self.0.lock().unwrap_or_else(|e|e.into_inner());
        inner.playing=Some((pid,start));
        inner.refresh();
        Play(self.clone(),pid)
    }
    fn set(&self,base:&Path,enabled:bool)->Result<Info>{
        let mut inner=self.0.lock().unwrap_or_else(|e|e.into_inner());
        if !enabled {
            inner.enabled=false;
            inner.refresh();
        }
        settings::atomic_write(&base.join(PREF),if enabled {b"on"} else {b"off"})?;
        if enabled && !inner.enabled {
            inner.enabled=true;
            inner.refresh();
        }
        Ok(inner.info())
    }
}
#[tauri::command]
pub(crate) fn discord_presence(state:State<'_,Launcher>)->Info {
    state.discord.0.lock().unwrap_or_else(|e| e.into_inner()).info()
}
#[tauri::command]
pub(crate) fn set_discord_presence(state:State<'_,Launcher>,enabled:bool)->Reply<Info>{
    crate::reply(state.discord.set(&state.base,enabled))
}

async fn send(s:&mut (impl AsyncWrite+Unpin),op:u32,body:&[u8])->Result<()>{
    s.write_u32_le(op).await?;
    s.write_u32_le(body.len() as u32).await?;
    s.write_all(body).await?;
    s.flush().await?;
    Ok(())
}

async fn next(s:&mut (impl AsyncRead+AsyncWrite+Unpin))->Result<Value> {
    loop {
        let op=s.read_u32_le().await?;
        let len=s.read_u32_le().await? as usize;
        ensure!(len<=MAX,"Oversized Discord message");
        let mut b=vec![0;len];
        s.read_exact(&mut b).await?;
        match op {
            1 => {
                let frame:Value=serde_json::from_slice(&b)?;
                ensure!(frame["evt"]!="ERROR", "Discord declined the activity");
                return Ok(frame)
            }
            3 => send(s,4,&b).await?,
            4 => (),
            _ => bail!("Discord closed IPC"),
        }
    }
}

async fn publish(s:&mut (impl AsyncRead+AsyncWrite+Unpin),pid:u32,start:u64)->Result<u8>{
    send(s,0,&serde_json::to_vec(&json!({"v":1,"client_id":CLIENT}))?).await?;
    ensure!(next(s).await?["evt"]=="READY","Discord unavailable");
    let nonce=format!("astral-{pid}-{start}");
    let payload=json!({"cmd":"SET_ACTIVITY","nonce":nonce,"args":{"pid":pid,"activity":{
        "name":TITLE,"type":0,"timestamps":{"start":start},
        "assets":{"large_image":IMAGE,"large_text":TITLE}
    }}});
    send(s,1,&serde_json::to_vec(&payload)?).await?;
    loop {
        let frame=next(s).await?;
        if frame["cmd"]=="SET_ACTIVITY" && frame["nonce"]==nonce {
            let data=&frame["data"];
            let exact=data["name"]==TITLE && data["assets"]["large_image"].as_str()
                .is_some_and(|url|url.contains("bc3841c04a49a1648e83262f6cc1be6e"));
            return Ok(if exact {SHOWN} else {PARTIAL})
        }
    }
}

#[cfg(windows)]
async fn connect(pid:u32,start:u64,status:Arc<AtomicU8>) {
    use tokio::net::windows::named_pipe::ClientOptions;
    loop {
        for i in 0..10 {
            #[cfg(not(test))]
            let endpoint = format!(r"\\.\pipe\discord-ipc-{i}");
            // The test executable never connects to the user's Discord client.
            #[cfg(test)]
            let endpoint = format!(r"\\.\pipe\astral-qa-{}-{i}",std::process::id());
            let Ok(mut pipe)=ClientOptions::new().security_qos_flags(0).open(endpoint) else {continue};
            if let Ok(Ok(code))=timeout(Duration::from_secs(6),publish(&mut pipe,pid,start)).await {
                status.store(code,Ordering::Relaxed);
                while next(&mut pipe).await.is_ok() {}
                status.store(WAITING,Ordering::Relaxed);
                break;
            }
        }
        sleep(Duration::from_secs(12)).await;
    }
}
#[cfg(not(windows))]
async fn connect(_:u32,_:u64,_:Arc<AtomicU8>){}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;
    fn run(f:impl std::future::Future<Output=()>) {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
            .block_on(async {timeout(Duration::from_secs(5),f).await.unwrap()});
    }
    #[test]
    fn opt_in_is_local_idle_and_fail_closed() {
        let d=tempfile::tempdir().unwrap();
        let x=Controller::new(d.path());
        {
            let _play=x.start_play(7,11);
            assert!(x.0.lock().unwrap().worker.is_none());
        }
        assert_eq!(x.set(d.path(),true).unwrap().status,"ready");
        let x=Controller::new(d.path());
        assert_eq!(x.0.lock().unwrap().info().status,"ready");
        assert!(x.0.lock().unwrap().worker.is_none());
        x.set(d.path(),false).unwrap();
        fs::write(d.path().join(PREF),b"on-invalid").unwrap();
        assert!(!Controller::new(d.path()).0.lock().unwrap().enabled);
    }

    async fn read_frame(s:&mut (impl AsyncRead+Unpin),opcode:u32)->Value {
        assert_eq!(s.read_u32_le().await.unwrap(),opcode);
        let mut body=vec![0;s.read_u32_le().await.unwrap() as usize];
        s.read_exact(&mut body).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    #[test]
    fn discord_only_receives_the_approved_fields_and_correlates_the_reply() {
        run(async {
            for full in [true,false] {
                let (mut a,mut b)=duplex(4096);
                let peer=tokio::spawn(async move {
                    assert_eq!(read_frame(&mut b,0).await,json!({"client_id":CLIENT,"v":1}));
                    send(&mut b,3,br#"{"test":1}"#).await.unwrap();
                    assert_eq!(read_frame(&mut b,4).await,json!({"test":1}));
                    send(&mut b,1,br#"{"evt":"READY"}"#).await.unwrap();
                    let cmd=read_frame(&mut b,1).await;
                    assert_eq!(cmd["cmd"],"SET_ACTIVITY");
                    assert_eq!(cmd["args"],json!({"pid":71,"activity":{"name":"ASTRAL · Grand Theft Auto VI","type":0,
                        "timestamps":{"start":93},"assets":{"large_image":IMAGE,"large_text":TITLE}}}));
                    send(&mut b,1,br#"{"cmd":"SET_ACTIVITY","nonce":"old"}"#).await.unwrap();
                    let data=if full {cmd["args"]["activity"].clone()} else {json!({"name":"fallback"})};
                    send(&mut b,1,&serde_json::to_vec(&json!({"cmd":"SET_ACTIVITY","nonce":cmd["nonce"],"data":data})).unwrap()).await.unwrap();
                });
                assert_eq!(publish(&mut a,71,93).await.unwrap(),if full {SHOWN} else {PARTIAL});
                peer.await.unwrap();
            }
        });
    }

    #[cfg(windows)]
    #[test]
    fn renamed_child_exclusively_owns_the_discord_pipe() {
        use std::{os::windows::process::CommandExt,process::{Command,Stdio}};
        use tokio::net::windows::named_pipe::ServerOptions;
        let Some(exe) = std::env::var_os("ASTRAL_QA_FORK_EXE") else { return };
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("runtime");
        fs::create_dir(&dir).unwrap();
        let game=dir.join("ASTRAL.exe");
        fs::copy(exe,&game).unwrap();
        crate::trainer::digest(&game,crate::trainer::pin("fork",env!("CARGO_PKG_VERSION")).unwrap(),256<<20).unwrap();
        let x=Controller::new(d.path());
        x.set(d.path(),true).unwrap();
        let endpoint=format!(r"\\.\pipe\astral-qa-{}-0",std::process::id());
        run(async {
            let mut server=ServerOptions::new().first_pipe_instance(true).create(&endpoint).unwrap();
            let mut child=Command::new(&game).current_dir(&dir).creation_flags(0x08000000)
                .env("LOCALAPPDATA",d.path()).env("APPDATA",d.path())
                .env("LARP_DATA_DIR",d.path()).env("LARP_CACHE_DIR",d.path())
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).arg("--help").spawn().unwrap();
            let pid=child.id();
            assert_ne!(pid,std::process::id());
            assert!(crate::astral_session::astral_game(pid));
            let session=x.play(&child,123);
            server.connect().await.unwrap();
            assert_eq!(read_frame(&mut server,0).await,json!({"v":1,"client_id":CLIENT}));
            send(&mut server,1,br#"{"evt":"READY"}"#).await.unwrap();
            let command=read_frame(&mut server,1).await;
            assert_eq!(command["args"]["pid"],pid);
            assert_eq!(command["args"]["activity"]["name"],TITLE);
            assert_eq!(command["args"]["activity"]["assets"]["large_image"],IMAGE);
            let ack=json!({"cmd":"SET_ACTIVITY","nonce":command["nonce"],"data":command["args"]["activity"]});
            send(&mut server,1,&serde_json::to_vec(&ack).unwrap()).await.unwrap();
            while x.0.lock().unwrap().info().status!="connected" { sleep(Duration::from_millis(10)).await; }
            assert!(child.wait().unwrap().success());
            drop(session);
            assert!(matches!(server.read_u32_le().await,Err(_)));
            assert_eq!(x.0.lock().unwrap().info().status,"ready");
        });
    }

    #[test]
    fn discord_disconnect_bad_length_and_refusal_are_nonfatal() {
        run(async {
            for mode in 0..3 {
                let (mut a,mut b)=duplex(1024);
                if mode==0 {
                    b.write_u32_le(1).await.unwrap();b.write_u32_le(0xffff_ffff).await.unwrap();
                } else {send(&mut b,if mode==1 {2} else {1},br#"{"evt":"ERROR"}"#).await.unwrap();}
                assert!(publish(&mut a,2,1).await.is_err());
            }
        });
    }
}

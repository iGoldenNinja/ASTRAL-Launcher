// ASTRAL story trainer for the pinned local ViceHook runtime.
#include "input.h"
namespace astral {
void cleanup(){
    cam.stop();
    if(open)closeMenu();
    resetEffects();
    for(auto& entry:fleet.cars)fleet.release(entry.v);
    if(claim>0){inputRelease(claim);claim=0;}
    for(int i:art)if(i>=0)releaseTexture(i);
}
void run(){
    if(getGameVersion()!=stash::kGameBuild||!nativeExists(stash::kPlayerPed)){log("Incompatible game");return;}
    wchar_t path[MAX_PATH+1]{};
    DWORD length=GetModuleFileNameW(module,path,MAX_PATH);
    if(!length||length>=MAX_PATH)return;
    folder=fs::path(path).parent_path()/L"Astral";
    prefs.read();keyClaim();
    unloadHandlerRegister(module,cleanup);
    log("Story trainer loaded");
    Tick poll=0,stable=0,distinct=0;
    bool welcome=false;
    for(;;){
        now=GetTickCount64();
        bool active=open||cam.running()||travel.watch||buffs.active()||protectedCar.valid()||checkWanted||trunk.job.busy||!pending.empty()||speed!=3||showSpeed||showCoords;
        if(active||now>=poll){
            poll=now+220;
            refresh();
            if(ready){
                if(!stable)stable=now;
                if(!welcome&&now-stable>=1500){
                    welcome=true;loadArt();
                    tell(string("ASTRAL    •    ")+labels[prefs.key]+(prefs.pad?"    /    RB + D-pad Down":""),false,4800);
                }
                if(actor!=int(distinct)-1){
                    if(!distinct){history[0]={};history[1]={};}
                    distinct=Tick(actor+1);
                    if(open){dropAsk();if(here=="stash")trunk.scan(true);}
                }
            }else{
                stable=0;distinct=0;
                if(open)closeMenu();
            }
            effects();travel.tick();trunk.tick();
        }
        input();
        if(welcome)drawHud();
        WAIT(0);
    }
}
}
BOOL APIENTRY DllMain(HMODULE h,DWORD reason,LPVOID){
    if(reason==DLL_PROCESS_ATTACH){
        astral::module=h;keyboardHandlerRegister(astral::keys);scriptRegister(h,astral::run);
    }else if(reason==DLL_PROCESS_DETACH){keyboardHandlerUnregister(astral::keys);scriptUnregister(h);}
    return TRUE;
}

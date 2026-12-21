// ASTRAL 1.2.1 native Linux story menu for PengVIn mod ABI 1.4.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "input.h"
#include <mutex>

namespace pv {
struct Key {
    uint8_t code,modifiers;
    bool down,repeat;
};
static std::mutex lock;
static std::array<Key,128> buffer{};
static size_t length=0;
static bool overflow=false;
static bool welcome=false,disabled=false;
static uint64_t stable=0,poll=0;
static int prior=-1;

bool key(uintptr_t,uint8_t vk,bool down,uint16_t repeats,uint8_t mods) noexcept{
    if(vk>=VK_GAMEPAD_A&&vk<=VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT)return false;
    try{
        std::lock_guard guard(lock);
        if(length<buffer.size())buffer[length++]={vk,mods,down,repeats>1};
        else overflow=true;
    }catch(...){return false;}
    return captured.load()||shortcut.load()==vk;
}
bool mouse(uintptr_t,uint8_t buttons,int32_t,int32_t,int32_t steps) noexcept{
    mouseButtons=buttons;wheel.fetch_add(steps);return captured.load();
}
void keysPending(){
    std::array<Key,128> events{};size_t count=0;
    {
        std::lock_guard guard(lock);
        if(overflow){
            overflow=false;length=0;astral::pending.clear();std::fill_n(astral::keyState,256,false);return;
        }
        count=length;std::copy_n(buffer.begin(),length,events.begin());length=0;
    }
    for(size_t i=0;i<count;++i){
        auto k=events[i];
        if(k.code!=VK_SHIFT)astral::keyState[VK_SHIFT]=(k.modifiers&PENGVIN_MOD_SHIFT)!=0;
        if(k.code!=VK_CONTROL)astral::keyState[VK_CONTROL]=(k.modifiers&PENGVIN_MOD_CTRL)!=0;
        astral::keys(k.code,1,0,0,(k.modifiers&PENGVIN_MOD_ALT)!=0,
                     k.repeat||astral::keyState[k.code],!k.down);
    }
}
void releaseInput(){
    if(focus)inputOwnerPop(focus);
    astral::owner=0;astral::open=false;astral::pending.clear();
    std::fill_n(astral::keyState,256,false);
}
void tick(uintptr_t,uint32_t,double,bool playerReady) noexcept{
    using namespace astral;
    if(!host||disabled)return;
    try{
        if(!playerReady||!host->natives.on_script_thread()){
            releaseInput();ready=false;stable=0;poll=0;focusLast=false;
            std::lock_guard guard(lock);length=0;return;
        }
        {std::lock_guard guard(screenLock);viewport=display;}
        now=GetTickCount64();
        if(focus&&(!viewport.valid()||!inputOwnerIsTop(focus)||!host->input.window_focused())){
            if(cam.running())cam.stop();
            if(astral::open)closeMenu();
            releaseInput();
        }
        if(focus)blockGameInput(block);
        keysPending();
        bool active=astral::open||cam.running()||travel.watch||buffs.active()||protectedCar.valid()||
          checkWanted||trunk.job.busy||!pending.empty()||speed!=3||showSpeed||showCoords;
        if(active||now>=poll){
            poll=now+220;
            refresh();
            if(ready){
                if(!stable)stable=now;
                if(!welcome&&now-stable>=1500){
                    welcome=true;loadArt();
                    tell(std::string("ASTRAL    •    ")+labels[prefs.key]+(prefs.pad?"    /    RB + D-pad Down":""),false,4800);
                }
                if(actor!=prior){
                    history[0]={};history[1]={};prior=actor;
                    if(astral::open){dropAsk();if(here=="stash")trunk.scan(true);}
                }
            }else{
                stable=0;
                if(astral::open)closeMenu();
            }
            effects();travel.tick();trunk.tick();
        }
        input();
        if(welcome&&viewport.valid())drawHud();
    }catch(...){
        disabled=true;releaseInput();logLine("ASTRAL stopped the trainer after a menu error.");
    }
}
void shutdown(uintptr_t) noexcept{
    if(!host)return;
    try{
        releaseInput();inputRelease(astral::claim);
        for(int& id:astral::art){if(id>=0)releaseTexture(id);id=-1;}
    }catch(...){}
    host=nullptr;disabled=true;
}
}
extern "C" __attribute__((visibility("default"))) bool pengvin_mod_entry(
    const pengvin_host_api_t *host,pengvin_mod_callbacks_t *callbacks) noexcept{
    if(!host||!callbacks||pv::host||pv::disabled||host->abi_version!=PENGVIN_MOD_ABI_VERSION||
       host->size<sizeof(*host)||callbacks->size<sizeof(*callbacks)||host->title_timestamp!=stash::kGameBuild||
       !host->data_dir.data||host->data_dir.len==0||host->data_dir.len>4096)return false;
    const auto &n=host->natives;const auto &i=host->input;const auto &d=host->draw2d;
    if(!n.exists||!n.invoke||!n.on_script_thread||!host->log||!i.focus||!i.block_title||
       !i.pad_state||!i.pad_vendor||!i.pointer_pos||!i.window_focused||!host->input_ext.focus_held||
       !d.rect||!d.line||!d.text||!d.create_texture||!d.release_texture||!d.draw_image)return false;
    try{
        std::string name(reinterpret_cast<const char*>(host->data_dir.data),host->data_dir.len);
        if(name[0]!='/'||name.find('\0')!=std::string::npos)return false;
        astral::folder=std::filesystem::path(name);
        if(!pv::directory(astral::folder))return false;
        pv::host=host;astral::prefs.read();astral::keyClaim();
        *callbacks={sizeof(*callbacks),0,pv::tick,pv::overlay,pv::key,pv::mouse,nullptr,pv::shutdown};
        logLine("ASTRAL native story trainer 1.2.1 loaded");
        return true;
    }catch(...){pv::host=nullptr;return false;}
}

// Linux-only host simulation. Uses the exported interface, with no game or graphics driver.
#include "pengvin_mod.h"
#include <cassert>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <dlfcn.h>
#include <filesystem>
#include <fstream>
#include <set>
#include <string>
#include <thread>
#include <vector>
#include <iostream>
using std::string;
namespace fs=std::filesystem;
static bool held=false,focused=true,script=true,refuse=false;
static uint32_t buttons=0,blocked=0;
static int calls=0,draws=0,frames=0,images=0,releases=0,texture=0;
static int art=-1;
static float left=0,imageWidth=0,vw=1920,vh=1080;
static bool cursor=false,pointer=false;
static float mx=0,my=0;
static int fontProbes=0;
static void measure(uintptr_t,pengvin_utf8_t text,float scale,float* w,float* h){
    assert(text.len==43&&scale>=.25f&&scale<=16.f);
    *w=20.764f*scale*20;*h=scale*20;++fontProbes;
}
static std::set<string> labels;
static std::vector<string> trace;
static string s(pengvin_utf8_t text){return string(reinterpret_cast<const char*>(text.data),text.len);}
static pengvin_utf8_t wrap(const string& text){return {reinterpret_cast<const uint8_t*>(text.data()),text.size()};}
static bool invoke(uint64_t id,const uint64_t*,size_t argc,uint64_t* ret,size_t cap){
    assert(script&&argc<=32&&cap==16);calls++;
    switch(id){
        case 0x6471F11FF69D8A77ull:case 0xC2AFEF69CD5E1C47ull:
        case 0xD1F0E9882BD42914ull:case 0x0430B50DC8065BD9ull:*ret=1;break;
        case 0xE14D40F7F7B2B95Dull:*ret=0x072B3FF4u;break;
        case 0x6D738559B1B46693ull:case 0x88C97E5E37D82C5Full:case 0x4FA3A918D3A62600ull:case 0xB99BA0E3611EFFBBull:
            std::abort(); // The smoke test must never edit a record or wanted level.
        default:*ret=0;
    }
    return true;
}
static void logLine(uintptr_t,pengvin_log_level_t,pengvin_utf8_t msg){
    trace.push_back(s(msg));std::cout<<s(msg)<<'\n';
}
static void point(float x,float y){assert(std::isfinite(x)&&std::isfinite(y)&&x>=-.01f&&x<=vw+.01f&&y>=-.01f&&y<=vh+.01f);draws++;}
int main(int argc,char** argv){
    assert(argc==3);
    auto handle=dlopen(argv[1],RTLD_NOW|RTLD_LOCAL);if(!handle){std::cerr<<dlerror();return 2;}
    auto entry=reinterpret_cast<pengvin_mod_entry_fn>(dlsym(handle,PENGVIN_MOD_ENTRY_SYMBOL));assert(entry);
    fs::path data=fs::absolute(argv[2]);fs::create_directories(data);assert(!fs::exists(data/"preferences.txt"));
    string root=data.string(),id="Astral";
    pengvin_host_api_t h{};h.size=sizeof(h);h.mod_id=wrap(id);h.data_dir=wrap(root);
    h.title_timestamp=0x6AF783D4;h.log=logLine;
    h.natives.exists=[](uint64_t){return true;};h.natives.on_script_thread=[](){return script;};
    h.natives.invoke=invoke;
    h.input.focus=[](uintptr_t,bool v){if(v&&refuse)return false;held=v;return true;};
    h.input.block_title=[](uintptr_t,uint32_t n){blocked=n;};
    h.input_ext.focus_held=[](uintptr_t){return held;};
    h.input.pad_state=[](uint32_t,pengvin_pad_t* pad){pad->buttons=buttons;return true;};
    h.input.pad_vendor=[](uint32_t){return PENGVIN_PAD_VENDOR_XBOX;};
    h.input.set_cursor_visible=[](uintptr_t,bool visible){cursor=visible;};
    h.input.pointer_pos=[](float*x,float*y){*x=mx;*y=my;return pointer;};h.input.window_focused=[](){return focused;};
    h.draw2d.rect=[](uintptr_t,float x,float y,float w,float ht,uint32_t){point(x,y);point(x+w,y+ht);};
    h.draw2d.line=[](uintptr_t,float x,float y,float a,float b,float line,uint32_t){assert(line>=1&&line<=64);point(x,y);point(a,b);};
    h.draw2d.text=[](uintptr_t,pengvin_utf8_t text,float x,float y,float sz,uint32_t,int32_t){
        assert(sz>=.25f&&sz<=16.f&&x>1&&y>1);if(s(text)=="Player")assert(sz*20/vh>.010f&&sz*20/vh<.032f);
        point(x,y);labels.insert(s(text));};
    h.draw2d.create_texture=[](uintptr_t,pengvin_utf8_t n){assert(s(n)==(texture?"Astral/Day.png":"Astral/Night.png"));return texture++;};
    h.draw2d.draw_image=[](uintptr_t,int32_t img,float x,float y,float w,float ht,float){art=img;left=x/vw;imageWidth=w;assert(std::abs(ht/vh-.10044f)<.001f);point(x,y);point(x+w,y+ht);images++;};
    h.draw2d.release_texture=[](uintptr_t,int32_t){releases++;return true;};
    pengvin_mod_callbacks_t cb{};cb.size=sizeof(cb);
    assert(!entry(nullptr,&cb));assert(!entry(&h,nullptr));assert(!entry(&h,&cb)); // unsupported ABI
    h.abi_version=1;h.size--;assert(!entry(&h,&cb));h.size++;h.title_timestamp--;assert(!entry(&h,&cb));h.title_timestamp++;
    cb.size--;assert(!entry(&h,&cb));cb.size++;
    assert(entry(&h,&cb));assert(!entry(&h,&cb));assert(calls==0&&!held);
    auto tick=[&](bool ok=true){labels.clear();art=-1;cb.tick(0,++frames,1./60.,ok);};
    auto tap=[&](int code,int mods=0){cb.on_key(0,code,true,1,mods);cb.on_key(0,code,false,1,mods);tick();};
    tick(false);assert(calls==0&&!held);script=false;tick();assert(!calls&&!held);
    script=true;tick();assert(calls>0&&!held);
    std::this_thread::sleep_for(std::chrono::milliseconds(1510));tick();
    assert(texture==2&&!held&&draws==0&&cb.overlay);
    tap(0x73);assert(!held&&!cursor); // no invisible menu without a surface
    pengvin_overlay_t surface{};surface.size=sizeof(surface);surface.measure=measure;
    cb.overlay(0,nullptr);surface.height=NAN;cb.overlay(0,&surface);
    surface.height=vh;surface.width=vw;cb.overlay(0,&surface);
    assert(fontProbes>0);int probes=fontProbes;cb.overlay(0,&surface);assert(probes==fontProbes);
    refuse=true;tap(0x73);assert(!held);refuse=false;
    tap(0x73);assert(held&&art==0&&std::abs(left-.036f)<.0001f&&blocked==11);
    assert(labels.contains("Player")&&labels.contains("Settings"));
    assert(cursor);
    for(auto pair:std::vector<std::pair<float,float>>{{1280,720},{1920,1080},{2560,1440},{3840,2160},{3440,1440},{1024,768}}){
        vw=surface.width=pair.first;vh=surface.height=pair.second;
        cb.overlay(0,&surface);tick();assert(held&&cursor&&art==0);
        assert(std::abs(left-.036f)<.0001f&&std::abs(imageWidth/vh-.226f*16/9)<.001f);
        pointer=true;mx=left*vw+imageWidth/2;my=(.101f+.10044f+.043f+2.5f*.036f)*vh;
        cb.on_mouse(0,1,0,0,0);tick();assert(labels.contains("Restore health"));
        cb.on_mouse(0,0,0,0,0);tick();cb.on_mouse(0,2,0,0,0);tick();
        cb.on_mouse(0,0,0,0,0);tick();assert(labels.contains("Player")&&labels.contains("Settings"));
        pointer=false;
    }
    surface.width=0;cb.overlay(0,&surface);tick();assert(!held&&!cursor&&!blocked&&art<0);
    surface.width=vw;cb.overlay(0,&surface);tap(0x73);assert(held);
    for(int i=0;i<47;i++)tap(i%3?0x28:0x26);
    tap(0x73);assert(!held&&!blocked&&!cursor);
    buttons=0x880;tick();assert(held);tick();assert(held);
    buttons=0;tick();buttons=0x880;tick();assert(!held);buttons=0;tick();
    tap(0x73);assert(held);focused=false;tick();assert(!held&&!blocked);focused=true;tick();
    tap(0x73);assert(held);tap(0x23);tap(0x0D);assert(labels.contains("Day theme"));
    tap(0x28);tap(0x0D);assert(art==1);
    tap(0x28);tap(0x0D);assert(left>.6f);tap(0x0D);assert(left<.1f);
    std::ifstream file(data/"preferences.txt");string prefs;std::getline(file,prefs);
    assert(prefs.starts_with("Astral1 1 0 "));
    tap(0x73);assert(!held);tap('F',PENGVIN_MOD_CTRL);assert(held);
    tap('H');tap('E');tap('A');tap('L');assert(labels.contains("Heal")||labels.contains("heal|"));
    tick(false);assert(!held&&!blocked);
    cb.shutdown(0);assert(releases==2&&!held&&!cursor);dlclose(handle);
    std::cout<<"PASS ABI, output pixels at six resolutions, click into Player, focus loss on invalid surface, build guard, input refusal, player readiness, focus, F4, RB+Down, theme, side, search, preference write and shutdown. "
             <<frames<<" ticks, "<<draws<<" draw points, "<<images<<" art calls.\n";
}

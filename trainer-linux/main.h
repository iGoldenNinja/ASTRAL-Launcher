// ASTRAL's native PengVIn mod adapter. GPL-3.0-or-later.
// Only the public C ABI is used. All script calls are made by the host's tick callback.
#pragma once
#include "types.h"
#include "pengvin_mod.h"
#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstring>
#include <filesystem>
#include <fcntl.h>
#include <string>
#include <string_view>
#include <mutex>
#include <sys/stat.h>
#include <unistd.h>
#include <vector>
using HMODULE=void*;
using DWORD=uint32_t;
using WORD=uint16_t;
using BYTE=uint8_t;
using ULONGLONG=uint64_t;
enum : int {
    VK_BACK=8,VK_TAB=9,VK_RETURN=13,VK_SHIFT=16,VK_CONTROL=17,VK_MENU=18,VK_ESCAPE=27,
    VK_PRIOR=33,VK_NEXT,VK_END,VK_HOME,VK_LEFT,VK_UP,VK_RIGHT,VK_DOWN,VK_INSERT=45,
    VK_NUMPAD0=96,VK_NUMPAD2=98,VK_NUMPAD4=100,VK_NUMPAD5,VK_NUMPAD6,VK_NUMPAD8=104,
    VK_F1=112,VK_F2,VK_F3,VK_F4,VK_LSHIFT=160,VK_RSHIFT,VK_LCONTROL,VK_RCONTROL,
    VK_GAMEPAD_A=0xc3,VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT=0xda
};
constexpr uint32_t VH_BLOCK_KEYBOARD=PENGVIN_BLOCK_KEYBOARD,VH_BLOCK_PAD_NAV=PENGVIN_BLOCK_PAD_NAV,
    VH_BLOCK_MOUSE_POINTER=PENGVIN_BLOCK_MOUSE;
constexpr int VH_PAD_PLAYSTATION=PENGVIN_PAD_VENDOR_PLAYSTATION;
struct VhPad {WORD buttons;BYTE leftTrigger,rightTrigger;int16_t thumbLX,thumbLY,thumbRX,thumbRY;};
struct VhMouse {uint32_t size;float x,y;int inside;uint32_t buttons;int32_t wheel;};

namespace pv {
inline const pengvin_host_api_t *host=nullptr;
inline bool called=false;
inline uint32_t block=0;
inline int focus=0;
inline std::atomic<int> shortcut{VK_F4};
inline std::atomic<bool> captured{false};
inline std::atomic<uint32_t> mouseButtons{0};
inline std::atomic<int32_t> wheel{0};
inline pengvin_utf8_t view(std::string_view s){return {reinterpret_cast<const uint8_t*>(s.data()),s.size()};}
// This is the native PengVIn C ABI. Its draw2d list and pointer both use output
// pixels. Only the separate compatibility API accepts normalized coordinates.
// The overlay callback may run on a different thread: only copy scalar metrics
// between callbacks, never retain an overlay, its context or a borrowed function.
struct Viewport {
    float w{},h{};
    std::array<float,33> scales{};
    bool valid()const{return w>0&&h>0;}
    float textScale(float size)const{
        const float index=std::clamp(size*500.f,1.f,32.f);
        int k=int(index);
        return scales[k]+(scales[std::min(k+1,32)]-scales[k])*(index-k);
    }
    float aspect()const{return valid()?(16.f/9.f)*h/w:1.f;}
};
inline Viewport display{},viewport{}; // guarded publication, then one tick-local snapshot
inline std::mutex screenLock;
inline void overlay(uintptr_t,const pengvin_overlay_t *surface) noexcept{
    try{
        if(!surface||surface->size<sizeof(*surface)||!std::isfinite(surface->width)||
           !std::isfinite(surface->height)||surface->width<64||surface->height<64||
           surface->width>65536||surface->height>65536){
            std::lock_guard guard(screenLock);display={};return;
        }
        const float w=surface->width,h=surface->height;
        {
            std::lock_guard guard(screenLock);
            if(display.w==w&&display.h==h)return;
        }
        Viewport next{w,h};
        // Match upstream draw2d::normalized_text_scale. Measure only on first
        // presentation or resize and interpolate between two-per-mille em sizes.
        constexpr std::string_view sample="The quick brown fox jumps over the lazy dog";
        for(size_t k=1;k<next.scales.size();++k){
            const float px=float(k)*.002f*h,want=px*20.764f;
            float sc=std::clamp(px/16.f,.25f,16.f),best=sc,error=INFINITY;
            for(int n=0;surface->measure&&n<4;++n){
                float width=0,height=0;
                surface->measure(surface->ctx,view(sample),sc,&width,&height);
                if(!(width>0)||!std::isfinite(width))break;
                float miss=std::abs(width-want);
                if(miss<error){best=sc;error=miss;}
                if(miss<.005f)break;
                sc=std::clamp(sc*want/width,.25f,16.f);
            }
            next.scales[k]=best;
        }
        std::lock_guard guard(screenLock);display=next;
    }catch(...){}
}
inline bool directory(const std::filesystem::path &p){
    struct stat s{};
    return !::lstat(p.c_str(),&s)&&S_ISDIR(s.st_mode)&&s.st_uid==geteuid();
}
inline std::string read(const std::filesystem::path &p){
    char b[5200]{};
    int dir=::open(p.c_str(),O_DIRECTORY|O_RDONLY|O_CLOEXEC|O_NOFOLLOW);
    if(dir<0)return {};
    int file=openat(dir,"preferences.txt",O_RDONLY|O_CLOEXEC|O_NOFOLLOW|O_NONBLOCK);
    close(dir);if(file<0)return {};
    struct stat st{};
    ssize_t n=-1;
    if(!fstat(file,&st)&&S_ISREG(st.st_mode)&&st.st_nlink==1&&st.st_size>0&&st.st_size<5200&&st.st_uid==geteuid())
        n=::read(file,b,sizeof b);
    close(file);
    return n>0&&n==st.st_size?std::string(b,n):std::string{};
}
inline bool save(const std::filesystem::path &p,const std::string &s){
    if(s.empty()||s.size()>=5200)return false;
    const auto name=".prefs-"+std::to_string(getpid())+".tmp";
    int dir=::open(p.c_str(),O_DIRECTORY|O_RDONLY|O_CLOEXEC|O_NOFOLLOW);
    if(dir<0)return false;
    int file=openat(dir,name.c_str(),O_WRONLY|O_CREAT|O_CLOEXEC|O_EXCL|O_NOFOLLOW,0600);
    if(file<0){close(dir);return false;}
    bool ok=write(file,s.data(),s.size())==ssize_t(s.size())&&fsync(file)==0;
    if(close(file)!=0)ok=false;
    struct stat st{};int rc=fstatat(dir,"preferences.txt",&st,AT_SYMLINK_NOFOLLOW);
    ok=ok&&(rc<0?errno==ENOENT:S_ISREG(st.st_mode)&&st.st_nlink==1&&st.st_uid==geteuid());
    if(ok)ok=renameat(dir,name.c_str(),dir,"preferences.txt")==0;
    if(!ok)unlinkat(dir,name.c_str(),0);
    if(ok)ok=!fsync(dir);
    close(dir);
    return ok;
}
// There is no Linux service for Windows-only inventory, paint or spawn operations.
// Keep the rest of the original menu, including read-only inspection and controls.
inline bool unsupported(const std::string& id,const std::string& section){
    return id=="placebag"||id=="customs"||id=="respray"||id=="nearest"||
        id=="spawn"||id=="scene"||id=="armory"||section=="scene"||section=="spawn"||
        id.starts_with("w.")||id.starts_with("v.")||section=="paint"||section=="guns"||
        section.starts_with("class");
}
struct alignas(16) Call{
    uint64_t key{};
    uint64_t args[32]{},results[16]{};
    size_t n{};
};
inline Call call{};
}
inline void nativeInit(uint64_t id){pv::call={};pv::call.key=id;pv::called=false;}
inline void nativePush64(uint64_t v){if(pv::call.n<32)pv::call.args[pv::call.n]=v;++pv::call.n;}
inline bool nativeExists(uint64_t h){return pv::host&&pv::host->natives.exists(h);}
inline uint64_t* nativeCall(){
    auto &b=pv::call;
    pv::called=b.n<=32&&pv::host&&pv::host->natives.on_script_thread()&&nativeExists(b.key)&&
        pv::host->natives.invoke(b.key,b.args,b.n,b.results,16);
    if(!pv::called)std::fill_n(b.results,16,0);
    return b.results;
}
inline uint32_t getGameVersion(){return pv::host?pv::host->title_timestamp:0;}
inline void logLine(const char* s){if(pv::host)pv::host->log(pv::host->ctx,PENGVIN_LOG_INFO,pv::view(s));}
inline uint64_t GetTickCount64(){using namespace std::chrono;return duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count();}
inline int getPluginCount(){return 0;}
inline int entityOwnerGet(Entity,char*,int){return 0;}
inline bool entityOwnerSet(Entity,const char*){return false;}
inline bool spawnVehicle(uint64_t,Vector3,float,Vehicle *){return false;}
inline bool giveWeapon(Ped,uint32_t){return false;}
inline bool vehiclePaintNearest(Vehicle,int,uint32_t,uint32_t*,uint32_t*,float*){return false;}
inline bool paintNearest(int,uint32_t,uint32_t*,uint32_t*,float*){return false;}
inline int inputClaim(HMODULE,const char*,const int *key,int count,const char*){
    if(count!=1||!key)return 0;pv::shortcut=*key;return 1;
}
inline void inputRelease(int){pv::shortcut=0;}
inline int inputOwnerPush(HMODULE,const char* name,uint32_t mask){
    if(!pv::host||pv::focus||!pv::viewport.valid())return 0;
    const auto &i=pv::host->input;
    if(!i.focus(i.ctx,true))return 0;
    pv::block=mask;pv::captured=true;pv::focus=1;i.block_title(i.ctx,mask);
    if(i.set_cursor_visible&&(mask&VH_BLOCK_MOUSE_POINTER)&&name&&std::string_view(name)=="ASTRAL")
        i.set_cursor_visible(i.ctx,true);
    return pv::focus;
}
inline int inputOwnerTop(char*,int){return pv::focus;}
inline bool inputOwnerPop(int id){
    if(!pv::host||id<=0||id!=pv::focus)return false;
    pv::captured=false;pv::focus=0;pv::block=0;
    const auto &i=pv::host->input;if(i.set_cursor_visible)i.set_cursor_visible(i.ctx,false);
    i.block_title(i.ctx,0);i.focus(i.ctx,false);
    return true;
}
inline bool inputOwnerIsTop(int id){
    if(!pv::host||!id||id!=pv::focus)return false;
    const auto& i=pv::host->input_ext;
    return i.focus_held(i.ctx);
}
inline void blockGameInput(uint32_t mask){
    if(pv::host)pv::host->input.block_title(pv::host->input.ctx,pv::block|mask);
}
inline int keyToText(DWORD vk,char* text,int n){
    if(n<2||!text)return 0;
    if(vk>='A'&&vk<='Z')vk=vk-'A'+'a';
    if(vk==0xbd)vk='-';
    if((vk>='a'&&vk<='z')||(vk>='0'&&vk<='9')||vk==' '||vk=='-'){
        text[0]=char(vk);text[1]=0;return 1;
    }
    return 0;
}
inline int getPadKind(){return pv::host?pv::host->input.pad_vendor(0):0;}
inline bool getPadState(VhPad *p){
    pengvin_pad_t pad{};
    if(!pv::host||!p||!pv::host->input.pad_state(0,&pad))return false;
    static constexpr uint16_t map[]={0x10,0x20,0x1000,0x2000,0x4000,0x8000,1,2,4,8,0x100,0x200,0x40,0x80};
    p->buttons=0;
    for(int bit=0;bit<14;bit++)if(pad.buttons&(1u<<bit))p->buttons|=map[bit];
    return true;
}
inline bool getMouseState(VhMouse* m){
    if(!pv::host||!m||!pv::host->input.window_focused())return false;
    float x=0,y=0;
    if(pv::viewport.valid()&&pv::host->input.pointer_pos(&x,&y)&&std::isfinite(x)&&std::isfinite(y)){
        x/=pv::viewport.w;y/=pv::viewport.h;
        m->x=x;m->y=y;m->inside=x>=0&&y>=0&&x<=1&&y<=1;
    }
    m->buttons=pv::mouseButtons.load();m->wheel=pv::wheel.load();return true;
}
inline void drawRect(float x,float y,float w,float h,uint32_t rgba){
    const auto& v=pv::viewport;auto& d=pv::host->draw2d;d.rect(d.ctx,x*v.w,y*v.h,w*v.w,h*v.h,rgba);
}
inline void drawLine(float x,float y,float a,float b,float w,uint32_t rgba){
    const auto& v=pv::viewport;auto& d=pv::host->draw2d;
    d.line(d.ctx,x*v.w,y*v.h,a*v.w,b*v.h,std::clamp(w*v.h,1.f,64.f),rgba);
}
inline void drawGradient(float x,float y,float w,float h,uint32_t from,uint32_t to,int,float,float){
    int count=from==to?1:20;
    for(int i=0;i<count;++i){
        uint32_t color=0;
        for(int k=0;k<32;k+=8){
            int f=(from>>k)&255,t=(to>>k)&255;
            color|=uint32_t(f+(t-f)*i/std::max(1,count-1))<<k;
        }
        drawRect(x+w*i/count,y,w/count+.00001f,h,color);
    }
}
inline void drawPoly(const float* pts,int n,uint32_t c){
    for(int i=0;i<n;++i){int k=(i+1)%n;drawLine(pts[2*i],pts[2*i+1],pts[2*k],pts[2*k+1],.0015f,c);}
}
inline void drawTextFont(const char* s,float x,float y,float sz,uint32_t c,int align,int){
    const auto& v=pv::viewport;auto& d=pv::host->draw2d;
    d.text(d.ctx,pv::view(s),x*v.w,y*v.h,v.textScale(sz),c,align);
}
inline int createFont(const char*,int weight,BOOL){return weight;}
inline float getTextWidthFont(const char *s,float size,int){
    float width=0;
    for(auto p=reinterpret_cast<const unsigned char*>(s);*p;++p){
        if((*p&0xc0)==0x80)continue;
        width+=std::strchr("Il!.,:' i",*p)?.20f:std::strchr("MW@mw",*p)?.52f:.345f;
    }
    return width*size*pv::viewport.aspect();
}
inline int createTexture(const char* name){auto& d=pv::host->draw2d;return d.create_texture(d.ctx,pv::view(name));}
inline void preloadTextures(const int*,int){}
inline void releaseTexture(int id){auto& d=pv::host->draw2d;d.release_texture(d.ctx,id);}
inline void drawImage(int id,float x,float y,float w,float h,float opacity){
    const auto& v=pv::viewport;auto& d=pv::host->draw2d;d.draw_image(d.ctx,id,x*v.w,y*v.h,w*v.w,h*v.h,opacity);
}

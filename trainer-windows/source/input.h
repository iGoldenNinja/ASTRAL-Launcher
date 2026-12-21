#pragma once
#include "skin.h"
namespace astral {
struct Press { int key;bool ctrl,shift;char typed;};
std::deque<Press> pending;
bool focusLast=false;
void keys(DWORD code,WORD,BYTE,BOOL,BOOL alt,BOOL prev,BOOL up){
    if(code>=256||(code>=VK_GAMEPAD_A&&code<=VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT))return;
    keyState[code]=!up;
    if(up||prev||alt||pending.size()>=40)return;
    const bool ctrl=keyState[VK_CONTROL]||keyState[VK_LCONTROL]||keyState[VK_RCONTROL];
    const bool shift=keyState[VK_SHIFT]||keyState[VK_LSHIFT]||keyState[VK_RSHIFT];
    if(code==VK_CONTROL||code==VK_SHIFT||code==VK_MENU||code==VK_LCONTROL||code==VK_RCONTROL||code==VK_LSHIFT||code==VK_RSHIFT)return;
    char ascii[12]{};
    if(open&&here=="search"&&!ctrl)keyToText(code,ascii,12);
    if(open||cam.running()||int(code)==opens[prefs.key]||(ctrl&&code=='F'))pending.push_back({int(code),ctrl,shift,ascii[0]});
}
void onKey(Press key,bool pad){
    int k=key.key;
    if(cam.running()){
        if(k==VK_ESCAPE||k==VK_BACK||k==opens[prefs.key])cam.stop();
        return;
    }
    if(k==opens[prefs.key]){padLast=pad;showMenu();return;}
    if(key.ctrl&&k=='F'){
        padLast=false;
        if(!open)showMenu();if(open){searchTerm.clear();pages["search"].cursor=0;go("search");}return;
    }
    if(!open||!inputOwnerIsTop(owner))return;
    padLast=pad;
    if(!pad&&here=="search"){
        if(k==VK_BACK&&!searchTerm.empty()){searchTerm.pop_back();pages[here].cursor=0;dropAsk();syncList();return;}
        if(key.typed){addChar(key.typed);return;}
    }
    if((k==VK_UP||k==VK_DOWN)&&key.shift&&here=="pins"){
        sorting=true;shift(k==VK_UP?-1:1);sorting=false;return;
    }
    switch(k){
        case VK_UP:case VK_NUMPAD8:shift(-1);break;
        case VK_DOWN:case VK_NUMPAD2:shift(1);break;
        case VK_LEFT:case VK_NUMPAD4:select(-1);break;
        case VK_RIGHT:case VK_NUMPAD6:select(1);break;
        case VK_PRIOR:shift(-10);break;
        case VK_NEXT:shift(10);break;
        case VK_RETURN:case VK_NUMPAD5:select();break;
        case VK_ESCAPE:case VK_BACK:case VK_NUMPAD0:back();break;
        case VK_HOME:shift(-100000);break;
        case VK_END:shift(100000);break;
        case VK_TAB:pin();break;
        case VK_F1:if(here=="pins"){dropAsk();sorting=!sorting;}break;
    }
}
void pointerInput(const VhMouse& m,const VhMouse& old){
    if(!open||!prefs.pointer||!m.inside||!inputOwnerIsTop(owner))return;
    bool moved=std::abs(m.x-old.x)>.0007f||std::abs(m.y-old.y)>.001f;
    int pressed=int(m.buttons&~old.buttons);
    if(!moved&&!pressed&&m.wheel==old.wheel)return;
    pointerUntil=now+2600;padLast=false;
    if(pressed&2){back();return;}
    panel.refresh();
    if(m.wheel!=old.wheel){shift(m.wheel>old.wheel?-1:1);return;}
    if(m.x<panel.x||m.x>panel.r||m.y<panel.y||m.y>panel.end)return;
    if(m.y<panel.start){
        if((pressed&1)&&m.y>panel.y+panel.head&&m.x<panel.x+.035f)back();
        return;
    }
    auto& pg=pages[here];int i=pg.scroll+int((m.y-panel.start)/panel.h);
    if(i>=int(visible.size()))return;
    if(i!=pg.cursor){dropAsk();pg.cursor=i;}
    auto r=current();
    if(pressed&4){pin();return;}
    if((pressed&1)&&r){
        if(r->kind==Kind::Range&&m.x>panel.center)select(m.x>panel.r-panel.w*.21f?1:-1);
        else select();
    }
}
WORD lastPad=0;
Tick repeatAt=0,keyboardRepeat=0;int repeating=0;
bool chordActive=false;
void input(){
    VhMouse m{};m.size=sizeof m;
    bool focused=getMouseState(&m)!=0;
    VhPad pad{};getPadState(&pad);
    WORD b=pad.buttons,pressed=b&~lastPad;lastPad=b;
    VhMouse prev=cursor;cursor=m;
    if(!focused){
        if(focusLast)dropAsk();focusLast=false;
        std::fill_n(keyState,256,false);pending.clear();repeating=0;repeatAt=0;
        if(cam.running())cam.stop();
        return;
    }
    bool inherited=!focusLast;focusLast=true;
    auto keyTap=[&](int k){onKey({k,false,false,0},true);};
    if(prefs.pad&&(b&0x202)==0x202){
        if(!inherited&&!chordActive&&(pressed&0x202))keyTap(opens[prefs.key]);
        chordActive=true;blockGameInput(VH_BLOCK_PAD_NAV);pending.clear();return;
    }
    if(chordActive){
        if(!(b&0x202))chordActive=false;
        repeatAt=0;return;
    }
    if(cam.running()&&(pressed&0x2000)){cam.stop();return;}
    bool changed=open,wasCamera=cam.running();
    while(!pending.empty()){
        auto key=pending.front();pending.pop_front();
        onKey(key,false);
        if(key.key>=VK_LEFT&&key.key<=VK_DOWN){repeating=key.key;keyboardRepeat=now+345;}
        if(changed!=open||wasCamera!=cam.running()){pending.clear();break;}
    }
    if(cam.running()){cam.tick(pad);return;}
    if(!open||changed!=open||!inputOwnerIsTop(owner)||inherited)return;
    if(repeating&&!keyState[repeating])repeating=0;
    if(repeating&&now>=keyboardRepeat){
        keyboardRepeat=now+98;
        if(repeating==VK_UP||repeating==VK_DOWN||(current()&&current()->kind==Kind::Range))onKey({repeating,false,false,0},false);
    }
    if(pressed&0x2000)keyTap(VK_BACK);
    else if(pressed&0x1000)keyTap(VK_RETURN);
    else if(pressed&0x8000)keyTap(VK_TAB);
    else if(pressed&0x4000)keyTap(here=="pins"?VK_F1:VK_TAB);
    else if(pressed&0x100)keyTap(VK_PRIOR);
    else if(pressed&0x200)keyTap(VK_NEXT);
    else if((b&15)&&((pressed&15)||now>=repeatAt)){
        int k=b&1?VK_UP:b&2?VK_DOWN:b&4?VK_LEFT:VK_RIGHT;
        if((pressed&15)||k==VK_UP||k==VK_DOWN||(current()&&current()->kind==Kind::Range))keyTap(k);
        repeatAt=now+((pressed&15)?350:105);
    }
    if(!inherited&&open)pointerInput(m,prev);
}
}

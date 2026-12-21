#pragma once
#include "core.h"
namespace astral {
struct History { records::State initial{},last{};bool ours=false; } history[2];
int profile=0,want=1;
void changeRecord(int direction) {
    using namespace records;
    auto& h=history[profile];auto old=obtain(profile);
    if(!playing()||!old.valid())return warn("This record is unavailable");
    if(h.ours&&!old.same(h.last)){h.ours=false;return warn("Record changed in game. Review it first.");}
    if(direction==0&&!h.ours)return warn("No edit to restore");
    int target=old.tier()+direction;
    if(target<0||target>4)return warn("Already at the end of the scale");
    State dest=direction==0?h.initial:toTier(old,target);
    if(!update(profile,old,dest))return warn("Change unconfirmed. Check the record.");
    if(!h.ours)h.initial=old;
    h.ours=direction!=0;h.last=dest;
    tell(string(records::name[profile])+"  /  "+records::label[dest.tier()]+(direction?"":" restored"));
}
Tick checkWanted=0;
int expectStars=-1;
Ped wantedTarget{};
void wanted(int n){
    if(!playing()||!records::setWanted(player,n))return warn("Wanted level unavailable");
    checkWanted=now+400;expectStars=n;wantedTarget=player;
}
void healed(){
    if(!playing())return warn("Return to free roam");
    int h=ENTITY::GET_ENTITY_MAX_HEALTH(player,FALSE);
    if(h<=0||h>100000)return warn("Health unavailable");
    ENTITY::SET_ENTITY_HEALTH(player,h,Entity{},FALSE,FALSE);
    PED::CLEAR_PED_BLOOD_DAMAGE(player);PED::_RESTORE_PED_STAMINA(player,100.f);
    tell(fmt("Health  %d / %d     •     Stamina restored",ENTITY::GET_ENTITY_HEALTH(player),h));
}
struct Buffs {
    Ped owner{};bool god=false,hidden=false,sprint=false,noStars=false,noReload=false;
    bool active()const{return god||hidden||sprint||noStars||noReload;}
    void clear(){
        if(active() && exists(owner)){
            if(god)ENTITY::SET_ENTITY_INVINCIBLE(owner,FALSE);
            if(hidden)ENTITY::SET_ENTITY_VISIBLE(owner,TRUE);
            if(noReload)WEAPON::SET_PED_INFINITE_AMMO_CLIP(owner,FALSE);
        }
        *this={};
    }
    void set(bool& flag){
        if(!playing())return warn("Return to free roam");
        if(active()&&owner!=player){clear();return warn("Character changed. Effects reset.");}
        owner=player;
        if(&flag==&god && !flag && !ENTITY::GET_ENTITY_CAN_BE_DAMAGED(player))return warn("Character already protected");
        if(&flag==&hidden && !flag && !ENTITY::IS_ENTITY_VISIBLE(player))return warn("Character already hidden");
        flag=!flag;
        if(&flag==&god)ENTITY::SET_ENTITY_INVINCIBLE(owner,god);
        if(&flag==&hidden)ENTITY::SET_ENTITY_VISIBLE(owner,!hidden);
        if(&flag==&noReload)WEAPON::SET_PED_INFINITE_AMMO_CLIP(owner,noReload);
    }
    Tick next=0;
    void tick(){
        if(!active())return;
        if(!ready||player!=owner){clear();return;}
        if(sprint)PED::_RESTORE_PED_STAMINA(owner,100.f);
        if(now<next)return;next=now+220;
        if(noStars&&stars>0)records::setWanted(owner,0);
        if(god)ENTITY::SET_ENTITY_INVINCIBLE(owner,TRUE);
        if(hidden&&ENTITY::IS_ENTITY_VISIBLE(owner))ENTITY::SET_ENTITY_VISIBLE(owner,FALSE);
    }
} buffs;
enum class Service{Fix,Wash,Tyres,Motor,Stop,Close,Paint,Guard};
struct Swatch{u32 rgb;const char* name;};
constexpr Swatch swatches[]={{0x7272f6,"Orbit"},{0xc693e4,"Orchid"},{0xa665b4,"Amethyst"},{0x151322,"Eclipse"},{0x6be6b5,"Sea glass"},{0xf4f7f5,"Pearl"},{0xff90ad,"Rosé"},{0xff8844,"Tangerine"},{0x087fa6,"Lagoon"},{0xce1b44,"Cherry"},{0x171717,"Obsidian"},{0x909199,"Titanium"}};
int paint=0,paintSlot=1;
Vehicle protectedCar{};
void unguard(){
    if(exists(protectedCar))ENTITY::SET_ENTITY_INVINCIBLE(protectedCar,FALSE);
    protectedCar={};
}
void service(Service action){
    if(action==Service::Guard && protectedCar.valid()){unguard();return;}
    if(!driving())return warn("Take the driver’s seat first");
    auto v=vehicle;
    switch(action){
    case Service::Fix: VEHICLE::SET_VEHICLE_FIXED(v);tell("Vehicle repaired");break;
    case Service::Wash: VEHICLE::SET_VEHICLE_DIRT_LEVEL(v,0.f);tell("Vehicle washed");break;
    case Service::Tyres: for(int t=0;t<8;++t)VEHICLE::SET_VEHICLE_TYRE_FIXED(v,t);tell("Tires repaired");break;
    case Service::Motor: VEHICLE::SET_VEHICLE_ENGINE_ON(v,TRUE,TRUE,FALSE);tell("Engine on");break;
    case Service::Stop: VEHICLE::SET_VEHICLE_ENGINE_ON(v,FALSE,TRUE,FALSE);tell("Engine off");break;
    case Service::Close: VEHICLE::SET_VEHICLE_DOORS_SHUT(v,FALSE);tell("Doors closed");break;
    case Service::Paint:{
        u32 actual=0;
        if(!vehiclePaintNearest(v,paintSlot,swatches[paint].rgb,nullptr,&actual,nullptr))return warn("Paint declined on this vehicle");
        tell(fmt("%s   •   Closest paint  #%06X",swatches[paint].name,actual));break;
    }
    case Service::Guard:
        if(!ENTITY::GET_ENTITY_CAN_BE_DAMAGED(v))return warn("Vehicle already protected");
        ENTITY::SET_ENTITY_INVINCIBLE(v,TRUE);protectedCar=v;break;
    }
}
int speed=3,sky=-1,hour=19,minute=0;
bool frozen=false,showSpeed=false,showCoords=false;
constexpr float rates[]={.15f,.35f,.65f,1.f};
void weather(int i){
    if(!playing() && i>=0)return warn("Return to free roam");
    constexpr auto set=0x01F6A4A5A6E8B0E5ull;
    if(i<0){
        if(sky>=0){MISC::CLEAR_OVERRIDE_WEATHER();MISC::CLEAR_WEATHER_TYPE_PERSIST();sky=-1;}
        return;
    }
    if(!nativeExists(set))return warn("Weather unavailable");
    vh::invoke<void>(set,garage::key(library::skies[i].key),1,1,0,0.f,2,0);
    sky=i;tell(library::skies[i].title);
}
void setTime(int h,int m){
    if(!playing())return warn("Return to free roam");
    hour=h;minute=m;CLOCK::SET_CLOCK_TIME(h,m,0,FALSE);tell(fmt("Time set to %02d:%02d",h,m));
}
void resetEffects(){
    buffs.clear();unguard();weather(-1);
    if(frozen){CLOCK::PAUSE_CLOCK(FALSE,FALSE);frozen=false;}
    if(speed!=3){MISC::SET_TIME_SCALE(1.f);speed=3;}
    showSpeed=showCoords=false;
}
void effects(){
    if(checkWanted&&now>=checkWanted){
        checkWanted=0;
        if(player!=wantedTarget||stars!=expectStars)warn("Wanted level changed again");
        else tell(stars?fmt("Wanted level  %d",stars):"Wanted level cleared");
    }
    buffs.tick();
    if(protectedCar.valid()&&(vehicle!=protectedCar||!driving()))unguard();
    if(!ready&&(sky!=-1||speed!=3||frozen))resetEffects();
    if(speed!=3)MISC::SET_TIME_SCALE(rates[speed]);
}
bool gunsLoaded=false;
vector<library::Gear> validGear;
void findGear(){
    if(!ready||gunsLoaded)return;
    std::set<u32> seen;
    for(auto g:library::candidates)if(seen.insert(g.hash).second&&WEAPON::IS_WEAPON_VALID(g.hash))validGear.push_back(g);
    gunsLoaded=true;
    log(fmt("Validated %zu equipment IDs",validGear.size()));
}
void requestGear(library::Gear g){
    if(!playing()||!WEAPON::IS_WEAPON_VALID(g.hash))return warn("Item unavailable");
    if(WEAPON::HAS_PED_GOT_WEAPON(player,g.hash,0,FALSE))return warn("Already in inventory");
    auto p=player;
    if(!giveWeapon(p,g.hash)||!records::free(p)||!WEAPON::HAS_PED_GOT_WEAPON(p,g.hash,0,FALSE))return warn("Game declined the request");
    tell(string("Added  •  ")+g.name);
}
}

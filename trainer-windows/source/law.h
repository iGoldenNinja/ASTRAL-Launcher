#pragma once
#include "inventory.h"
#include <cmath>
#include <algorithm>
#include <string>
#include <optional>
#include <array>
#include <cstdio>
namespace records {
// Character identifiers and temperament bands from Kerosene 0.10.1-alpha (see notices).
constexpr uint64_t readScore=0xDBC5FD94E329B1B7ull,writeScore=0x4FA3A918D3A62600ull,
    readRank=0x6FD083FFCF8D1155ull,readFlag=0x8E7E5529D775CC9Full,writeFlag=0xB99BA0E3611EFFBBull;
constexpr uint64_t stars=0xF6740262543ACD06ull, resetStars=0x6D738559B1B46693ull, giveStars=0x88C97E5E37D82C5Full;
constexpr const char* label[]={"Professional","Hardened","Violent","Psycho","Irredeemable"};
constexpr const char* name[]={"Jason","Lucia"};
constexpr uint32_t names[]={0x257E5BACu,0x2FE5AF54u};
constexpr float typical[]={0.f,-26.f,-56.f,-85.f};
constexpr int id[]={7,5,4,2};
inline int active(Ped me){
    if(!me.valid()||getGameVersion()!=stash::kGameBuild||!nativeExists(stash::kPersistentCharacterFromPed)||!nativeExists(stash::kCharacterHash))return -1;
    auto a=vh::invoke<Entity>(stash::kPersistentCharacterFromPed,me);if(!a.valid())return -1;
    const auto h=vh::invoke<uint32_t>(stash::kCharacterHash,a);
    return h==stash::kJason?0:h==stash::kLucia?1:-1;
}
inline bool free(Ped me) {
    if(getGameVersion()!=stash::kGameBuild || !me.valid())return false;
    for(uint64_t n:{0xD1F0E9882BD42914ull,0x18AFB44582A4E077ull,0x0430B50DC8065BD9ull,0xAD6886E212DF34E0ull})
        if(!nativeExists(n))return false;
    return vh::invoke<bool>(0xD1F0E9882BD42914ull,me) && !vh::invoke<bool>(0x18AFB44582A4E077ull,me)
        && vh::invoke<bool>(0x0430B50DC8065BD9ull) && !vh::invoke<bool>(0xAD6886E212DF34E0ull)
        && me==vh::invoke<Ped>(stash::kPlayerPed) && active(me)>=0;
}
constexpr int band(float f) { return f>-11?0:f>-41?1:f>-71?2:3; }
struct State {
    float score=0;int condition=0;int reported=-1;
    int tier()const{return condition==3?4:band(score);}
    bool valid()const{return std::isfinite(score)&&score>=-100.f && score<=10.f && (condition==0 || condition==3)
        && (condition==3 || reported==id[band(score)]);}
    bool same(const State& s) const {return condition==s.condition && std::fabs(score-s.score)<0.002f;}
};
inline State obtain(int who){
    if(who<0||who>1||getGameVersion()!=stash::kGameBuild)return {};
    for(auto h:{readScore,readFlag,readRank,writeScore,writeFlag})if(!nativeExists(h))return {};
    auto key=names[who];
    return {vh::invoke<float>(readScore,key),vh::invoke<int>(readFlag,key),vh::invoke<int>(readRank,key)};
}
inline State toTier(const State& s,int tier){
    if(tier<0||tier>4||!s.valid())return {};
    return tier==4?State{s.score,3,s.reported}:State{typical[tier],0,id[tier]};
}
inline bool update(int who, const State& before,const State& want){
    if(who<0||who>1||!before.valid()||!want.valid()||!free(vh::invoke<Ped>(stash::kPlayerPed)))return false;
    auto current=obtain(who);
    if(!current.valid()||!current.same(before))return false;
    const auto k=names[who];
    if(current.condition==3 && want.condition==0)vh::invoke<void>(writeFlag,k,0);
    if(std::fabs(want.score-current.score)>=0.002f)vh::invoke<void>(writeScore,k,want.score);
    if(want.condition==3 && current.condition!=3)vh::invoke<void>(writeFlag,k,3);
    State test=obtain(who);
    return test.valid()&&test.same(want);
}
inline int wanted(Ped p){return p.valid()&&nativeExists(stars)?vh::invoke<int>(stars,p):-1;}
inline bool setWanted(Ped p,int n){
    if(!free(p)||!nativeExists(resetStars)||!nativeExists(giveStars)||n<0||n>5)return false;
    vh::invoke<void>(resetStars,p);
    if(n)vh::invoke<void>(giveStars,p,n);
    return true;
}
static_assert(band(0)==0&&band(-11)==1&&band(-41)==2&&band(-71)==3&&band(-100)==3);
}


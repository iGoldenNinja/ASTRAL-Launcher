#pragma once
#include "core.h"
namespace astral {
Vector3 point(float x,float y,float z){return {x,y,z,0.f};}
Vector3 where(Entity e){return ENTITY::GET_ENTITY_COORDS(e,FALSE);}
bool sane(Vector3 p){return std::isfinite(p.x)&&std::isfinite(p.y)&&std::isfinite(p.z)&&
    std::abs(p.x)<27000&&std::abs(p.y)<27000&&p.z>-100&&p.z<1500;}
float dist(Vector3 a,Vector3 b){
    const float x=a.x-b.x,y=a.y-b.y,z=a.z-b.z;return std::sqrt(x*x+y*y+z*z);
}
bool surface(Vector3& p){
    alignas(16) float height[4]{},normal[4]{};
    if(!sane(p)||!MISC::GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD(point(p.x,p.y,1000.f),reinterpret_cast<Any>(height),reinterpret_cast<Any>(normal)))return false;
    p.z=height[0];if(!sane(p)||p.z< -5.f||p.z>950.f || (normal[2]!=0 && normal[2]<.68f))return false;
    alignas(16) float sea[4]{};
    if(WATER::GET_WATER_HEIGHT_NO_WAVES(point(p.x,p.y,p.z+4.f),reinterpret_cast<Any>(sea)) && sea[0]>p.z+.24f)return false;
    return true;
}
bool vacant(Vector3 p,float radius,Entity exempt={}){
    for(int k:{VH_WORLD_PEDS,VH_WORLD_VEHICLES}){
        std::array<Entity,1536> list{};
        int n=worldGetAll(k,list.data(),static_cast<int>(list.size()));
        if(n<0||n>static_cast<int>(list.size()))return false;
        for(int j=0;j<n;++j)if(list[j]!=exempt&&exists(list[j])&&dist(where(list[j]),p)<radius+(k==VH_WORLD_VEHICLES?1.8f:0.f))return false;
    }
    return true;
}
void moveTo(Entity e,Vector3 p){ENTITY::SET_ENTITY_COORDS(e,p,FALSE,FALSE,FALSE,FALSE,-1.f);}
struct Places {
    std::optional<Vector3> bookmarks[5]{},back;
    int choice=0,hop=5;
    Tick watch=0;
    Ped mover{};
    Vector3 origin{},destination{};
    void mark(){
        if(!playing()||!sane(where(player)))return warn("Position unavailable");
        bookmarks[choice]=where(player);tell(fmt("Position %d saved for this session",choice+1));
    }
    void warp(Vector3 p,bool known){
        if(!playing()||!sane(p)||vehicle.valid()||!PED::IS_PED_ON_FOOT(player)||ENTITY::GET_ENTITY_SPEED(player)>1.6f||watch)
            return warn("Stand still on foot and try again");
        if(!ENTITY::HAS_COLLISION_LOADED_AROUND_ENTITY(player))return warn("Waiting for ground data");
        auto before=where(player);
        if(dist(before,p)<2.f)return warn("Already at this position");
        if(dist(before,p)>350.f)return warn("Choose a closer point within 350 m");
        const float hint=p.z;
        if(!surface(p)||(known&&std::abs(p.z-hint)>3.f))return warn("No safe loaded ground here");
        p.z+=.95f;
        if(!vacant(p,1.1f,player))return warn("Landing area occupied");
        STREAMING::REQUEST_COLLISION_AT_COORD(p);
        origin=before;destination=p;mover=player;watch=now+2400;
        moveTo(mover,p);tell("Checking landing…",false,1000);
    }
    void tick(){
        if(!watch)return;
        if(!ready||mover!=player||vehicle.valid()){watch=0;return;}
        const auto p=where(mover);
        if(!sane(p)||p.z<destination.z-2.5f||ENTITY::IS_ENTITY_IN_WATER(mover)||
           (now+1500>watch&&!ENTITY::HAS_COLLISION_LOADED_AROUND_ENTITY(mover))){
            watch=0;moveTo(mover,origin);return warn("Unsafe landing. Returned to start.");
        }
        if(now>=watch){watch=0;if(dist(p,origin)>1.2f){back=origin;tell("Landed  •  Return point saved");}else warn("Travel unconfirmed");}
    }
    void waypoint(){
        if(!HUD::IS_WAYPOINT_ACTIVE())return warn("Set a waypoint on the map");
        Vector3 p=MAP::_GET_WAYPOINT_COORDS();p.z=0;warp(p,false);
    }
    void forward(){
        if(!playing())return warn("Character unavailable");
        warp(ENTITY::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS(player,point(0,float(hop),0)),true);
    }
} travel;
struct Fleet {
    static constexpr const char* tag="ASTRAL / Scene";
    struct Entry {Vehicle v;string label;};
    vector<Entry> cars;
    int pick=0,forward=9,lateral=0;float yaw=0.f;
    bool owned(Vehicle v){
        char name[80]{};return exists(v)&&entityOwnerGet(v,name,sizeof name)>0&&std::strcmp(name,tag)==0;
    }
    void compact(){
        std::erase_if(cars,[&](const Entry& item){return !owned(item.v);});
        pick=std::clamp(pick,0,std::max(0,int(cars.size())-1));
    }
    Vehicle selected(){return pick>=0&&pick<int(cars.size())&&owned(cars[pick].v)?cars[pick].v:Vehicle{};}
    bool parked(Vehicle v){
        if(!owned(v)||v==vehicle||!playing()||dist(where(v),where(player))>70.f)return false;
        return VEHICLE::GET_VEHICLE_NUMBER_OF_PASSENGERS(v)==0&&!VEHICLE::GET_DRIVER_OF_VEHICLE(v).valid()&&ENTITY::GET_ENTITY_SPEED(v)<.75f;
    }
    bool spot(Vector3& pos,Vehicle current={}){
        if(!playing()||vehicle.valid()||ENTITY::GET_ENTITY_SPEED(player)>1.5f)return false;
        pos=ENTITY::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS(player,point(float(lateral),float(forward),0.f));
        if(!surface(pos)||std::abs(pos.z-where(player).z)>3.8f)return false;
        pos.z+=.8f;
        if(MISC::IS_POSITION_OCCUPIED(pos,2.f,FALSE,TRUE,TRUE,FALSE,FALSE,current,FALSE))return false;
        return vacant(pos,3.f,current);
    }
    void create(models::Model m){
        compact();
        if(cars.size()>=6)return warn("Release a scene car first");
        Vector3 pos{};
        if(!spot(pos))return warn("Stand on foot facing a clear, flat road");
        const float a=ENTITY::GET_ENTITY_HEADING(player)+yaw;
        if(!std::isfinite(a))return warn("Heading unavailable");
        Vehicle v{};
        log(string("Requesting scene vehicle  ")+m.name);
        if(!spawnVehicle(models::modelKey(m.name),pos,a,&v)||!exists(v))return warn("Game declined this vehicle");
        ENTITY::SET_ENTITY_VISIBLE(v,TRUE);
        if(!entityOwnerSet(v,tag))return warn("Car spawned without scene controls");
        cars.push_back({v,display(m.name)});pick=int(cars.size())-1;
        tell("Spawned  •  "+display(m.name));
    }
    void release(Vehicle v){
        if(!owned(v))return;
        entityOwnerSet(v,nullptr);
        if(v!=vehicle&&!VEHICLE::GET_DRIVER_OF_VEHICLE(v).valid()&&VEHICLE::GET_VEHICLE_NUMBER_OF_PASSENGERS(v)==0){
            alignas(16) Entity ref=v;ENTITY::SET_ENTITY_AS_NO_LONGER_NEEDED(reinterpret_cast<Any>(&ref));
        }
    }
    void modify(int kind){
        auto v=selected();
        if(!parked(v))return warn("Select a nearby, empty parked scene car");
        if(kind==0){Vector3 pos{};if(!spot(pos,v))return warn("Choose a clear spot on foot");moveTo(v,pos);}
        if(kind==1)ENTITY::SET_ENTITY_HEADING(v,ENTITY::GET_ENTITY_HEADING(player)+yaw);
        if(kind==2){release(v);compact();tell("Released to the game");}
        if(kind==3){VEHICLE::SET_VEHICLE_FIXED(v);VEHICLE::SET_VEHICLE_DIRT_LEVEL(v,0.f);}
    }
} fleet;
bool road(const char* s){
    return strcmp(s,"Boats")&&strcmp(s,"Helicopters")&&strcmp(s,"Planes")&&strcmp(s,"Industrial & Utility")&&strcmp(s,"Emergency & Military")&&strcmp(s,"Vans & Buses");
}
}

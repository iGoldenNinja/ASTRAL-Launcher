#pragma once
#include "inventory.h"
#include <vector>
#include <string>
// Read inventory nodes through the published game interface. No save parsing.
namespace garage {
using namespace stash;
constexpr uint32_t key(const char* s) {
    uint32_t h=0;
    while(*s){h+=static_cast<unsigned char>(*s++); h+=h<<10; h^=h>>6;}
    h+=h<<3; h^=h>>11; return h+(h<<15);
}
constexpr uint32_t personal=key("vehicle_storage_personal");
constexpr uint32_t trunkSlot=key("slotid_trunk");
static_assert(key("jason")==0x257e5bacu && key("lucia")==0x2fe5af54u);
inline bool get(int inv,const Guid& guid,Item& out) {
    alignas(16) Guid id=guid;
    out=Item{};
    return id.valid() && vh::invoke<bool>(kGetItem,inv,&id,&out,false) && out.guid==guid && out.type && out.type!=UINT32_MAX && !out.expired;
}
inline bool each(int inv,const Item& parent,unsigned index,Item& out) {
    alignas(16) Guid g=parent.guid;
    out=Item{};
    return index<parent.children && vh::invoke<bool>(kGetChild,inv,&g,index,&out)
       && out.guid.valid() && out.parent==parent.guid && out.type && out.type!=UINT32_MAX && !out.expired;
}
inline bool rootNode(int inv, Item& out) {
    alignas(16) Guid root{}, wardrobe{};
    if(!vh::invoke<bool>(kGuidFromItem,inv,&root,0x350BCC77u,0x3DABBFA7u,&wardrobe))return false;
    for(int n=0;n<5;n++){
        if(!get(inv,wardrobe,out))return false;
        if(!out.parent.valid())return out.type==0x48C58E62u && out.guid.valid();
        wardrobe=out.parent;
    }
    return false;
}
inline int capacity(uint32_t item){
    for(int n: {2,4,6,10,16}) if(item==key(("vehicle_trunk_storage_"+std::to_string(n)).c_str()))return n;
    return 0;
}
inline uint32_t indexSlot(int i){return key(("slotid_trunk_slot_"+std::to_string(i)).c_str());}
}

namespace garage {
using namespace stash;
constexpr uint32_t growler=key("vehiclespec_growler_base_spec_item");
constexpr uint32_t suv=key("vehiclespec_aleutian_base_spec_item");
struct Car {
    Guid vehicle{}, trunk{};
    uint32_t model=0;
    int size=0;
    std::map<uint32_t,Guid> slots;
    int vacant() const {
        for(int i=0;i<size;++i)if(!slots.count(indexSlot(i)))return i;
        return -1;
    }
};
inline bool cleanItem(const Item& x) {return x.quantity==1 && !x.expired && x.guid.valid() && x.type && x.type!=UINT32_MAX;}
inline bool findPart(int inv,const Item& node,uint32_t slot,uint32_t type,Item& result,int bound){
    if(node.children>static_cast<uint32_t>(bound))return false;
    bool found=false;
    for(unsigned i=0;i<node.children;++i){
        Item child{};
        // The root has abstract nodes which return false from GET_CHILD. Check known slots by ID instead.
        if(!each(inv,node,i,child))return false;
        if(child.slot!=slot)continue;
        if(found || (type && child.type!=type) || !cleanItem(child))return false;
        result=child;found=true;
    }
    return found;
}
inline bool namedChild(int inv,const Item& p,uint32_t type,uint32_t slot,Item& o) {
    alignas(16) Guid id{},parent=p.guid;
    return vh::invoke<bool>(kGuidFromItem,inv,&parent,type,slot,&id) && id.valid()
        && get(inv,id,o) && o.type==type && o.parent==parent && o.slot==slot && cleanItem(o);
}
inline const char* cars(int inv,std::vector<Car>& out) {
    out.clear();
    Item root{},store{},mine{};
    if(!rootNode(inv,root)||!namedChild(inv,root,key("vehicle_storage"),0x54952067u,store)
        ||!namedChild(inv,store,personal,0x55a21112u,mine) || mine.children>8)return "Personal garage unavailable";
    for(unsigned i=0;i<mine.children;++i) {
        Item v{},tr{};
        if(!each(inv,mine,i,v)||!cleanItem(v)||!v.worn)continue;
        if(!findPart(inv,v,trunkSlot,0,tr,192))continue;
        int n=capacity(tr.type);
        if(!n || n>10 || tr.children>static_cast<uint32_t>(n) || tr.worn)continue;
        Car car{v.guid,tr.guid,v.type,n,{}};
        bool ok=true;
        for(unsigned j=0;j<tr.children;++j) {
            Item child{};if(!each(inv,tr,j,child) || !cleanItem(child)){ok=false;break;}
            bool known=false;for(int ix=0;ix<n;++ix)if(child.slot==indexSlot(ix))known=true;
            if(!known || !car.slots.emplace(child.slot,child.guid).second){ok=false;break;}
        }
        if(ok)out.push_back(car);
    }
    return out.empty() ? "No supported personal trunk" : nullptr;
}
struct Target {
    int inventory=-1;
    Ped ped{};
    uint32_t actor=0;
    Guid vehicle{},trunk{};
    uint32_t model=0;
    int size=0, index=-1;
    bool vehicleTarget()const { return vehicle.valid(); }
    static Target trunkTarget(const Bag& user,const Car& c, int slot){
        return {user.inventory,user.ped,user.actor,c.vehicle,c.trunk,c.model,c.size,slot};
    }
    static Target onFoot(const Bag& user){
        return {user.inventory,user.ped,user.actor,{},{},0,0,-1};
    }
};
inline const char* read(const Target& t,Bag& b) {
    Bag me{};
    auto fail=readBag(me);
    if(fail)return fail;
    if(me.inventory!=t.inventory || me.actor!=t.actor || me.ped!=t.ped)return "Character changed";
    if(!t.vehicleTarget()){ b=me;return nullptr; }
    if(!t.trunk.valid()||t.index<0||t.index>=t.size)return "Select a free trunk slot";
    std::vector<Car> list;
    if(auto error=cars(t.inventory,list))return error;
    for(auto& c:list){
        if(c.vehicle!=t.vehicle || c.trunk!=t.trunk || c.model!=t.model || c.size!=t.size)continue;
        b=Bag{};b.inventory=me.inventory;b.actor=me.actor;b.ped=me.ped;b.vehicle=c.vehicle;
        b.vehicleType=c.model;b.carrier=c.trunk;b.bagSlot=indexSlot(t.index);b.otherBags=c.slots;
        auto it=c.slots.find(b.bagSlot); if(it==c.slots.end())return nullptr;
        b.otherBags.erase(b.bagSlot);
        Item current{};
        if(!get(t.inventory,it->second,current)||current.parent!=c.trunk||current.slot!=b.bagSlot||!cleanItem(current))return "Check the trunk before using it";
        return readContents(b,current);
    }
    return "The selected vehicle changed";
}
}


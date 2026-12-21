#pragma once
#include "core.h"
namespace astral {
struct Trunk {
    cargo::Job job{};
    vector<garage::Car> cars;
    stash::Bag me{};
    int pick=0,preset=cargo::usual;
    bool prepared=false;
    garage::Target held{};
    stash::Bag empty{};
    string selected,summary,reason;
    Tick recheck=0;
    const char* read(bool initial=false){
        cars.clear();me={};
        if(!ready)return "Wait for free roam";
        if(auto e=stash::readBag(me))return e;
        auto fault=garage::cars(me.inventory,cars);
        if(fault)cars.clear();
        if(initial)pick=0;
        pick=std::clamp(pick,0,int(cars.size()));
        return nullptr;
    }
    bool carried() const{return pick<0||pick>=int(cars.size());}
    string targetName() const{
        if(!reason.empty())return "Unavailable";
        if(carried())return "On person";
        const auto& c=cars[pick];
        string label=c.model==garage::growler?"Growler":c.model==garage::suv?"Aleutian":fmt("Vehicle %d",pick+1);
        if(std::count_if(cars.begin(),cars.end(),[&](auto& car){return car.model==c.model;})>1)label+=fmt(" (#%d)",pick+1);
        return label;
    }
    void scan(bool reset=false){
        if(prepared||job.busy)return;
        auto e=read(reset);reason=e?e:"";summary=reason;
        if(e)return;
        if(carried())summary=me.emptySlot()?"Carry slot open  •  May reset on load":"Carry slot occupied";
        else summary=fmt("%d of %d slots free",cars[pick].size-int(cars[pick].slots.size()),cars[pick].size);
    }
    int total()const{return cargo::amounts[preset];}
    void inspect(){
        if(!playing())return warn("Return to free roam");
        if(!reason.empty())return warn(reason);
        if(carried()){
            stash::Bag b{};if(auto e=garage::read(garage::Target::onFoot(me),b))return warn(e);
            return tell(b.emptySlot()?"Carried slot empty":"Carried  •  "+currency(cargo::marked(b))+" in marked bills");
        }
        const auto& c=cars[pick];
        long long dollars=0;int bags=0;
        for(int i=0;i<c.size;++i){
            stash::Bag b{};if(auto e=garage::read(garage::Target::trunkTarget(me,c,i),b))return warn(e);
            if(b.guid.valid()){dollars+=cargo::marked(b);++bags;}
        }
        tell(targetName()+"  •  "+fmt("%d/%d",bags,c.size)+" occupied  •  "+currency(dollars)+" marked",false,4800);
    }
    string prepare(){
        if(job.busy||job.locked)return "Cargo is unavailable";
        if(!reason.empty())return reason;
        if(!playing())return "Return to free roam";
        if(!carried()&&std::count_if(cars.begin(),cars.end(),[&](auto& c){return c.model==cars[pick].model;})>1)return "Ambiguous vehicle. Choose another destination.";
        if(!carried()&&cars[pick].vacant()<0)return "Trunk is full";
        held=carried()?garage::Target::onFoot(me):garage::Target::trunkTarget(me,cars[pick],cars[pick].vacant());
        empty={};
        if(auto e=garage::read(held,empty))return e;
        if(!empty.emptySlot())return "Choose a free slot first";
        prepared=true;selected=targetName();return {};
    }
    void create(){
        if(!prepared)return warn("Preview this slot again");
        prepared=false;
        if(auto e=job.begin(held,empty,total()))return warn(e);
    }
    void tick(){
        if(job.busy){
            job.tick();
            if(!job.busy){
                if(job.complete){
                    tell(selected+"  •  "+currency(job.plan.dollars)+" marked bills verified",false,7500);
                    recheck=now+6500;
                }else warn(job.result?job.result:"Inspect cargo before continuing");
                scan();
            }
        }
        if(recheck && now>=recheck){
            recheck=0;stash::Bag after{};
            auto e=garage::read(job.target,after);
            if(!e&&job.prior.unchanged(after))log("Second read confirmed the same bag and all marked bills");
            else log("Second read unavailable or cargo moved. No retry.");
        }
    }
} trunk;
}

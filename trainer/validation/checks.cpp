// Pure checks. No graphics, game input, game process or mod loader needed.
// The SDK import library is delay-loaded and must not be resolved by this test.
#include "input.h"
#include <cstdio>
#include <cstdlib>
static int checked=0;
#define REQUIRE(x) do { ++checked; if(!(x)){std::fprintf(stderr,"Failed at %d: %s\n",__LINE__,#x);std::exit(2);} } while(false)
static void inventoryChecks(){
    using namespace cargo;
    for(int amount:amounts){
        Plan p(amount);REQUIRE(p.dollars==amount);
        REQUIRE(p.count>=2&&p.count<=5);
        REQUIRE(p.steps[0].item==satchel&&p.steps[0].n==1);
        Bag state{};state.inventory=4;state.carrier.words[2]=1;state.actor=kLucia;
        state.vehicle.words[0]=1;state.vehicleType=garage::growler;state.bagSlot=garage::indexSlot(0);
        int bundles=0;
        for(int j=0;j<p.count;++j){
            auto step=p.steps[j];
            REQUIRE(check(state,state,step)==Outcome::Waiting);
            auto filled=state;
            if(!j){filled.guid.words[0]=23;filled.type=satchel;}
            else{filled.quantities[step.item]+=step.n;bundles+=step.n;}
            REQUIRE(check(state,filled,step)==Outcome::Ok);
            auto bad=filled;bad.vehicle.words[0]=2;REQUIRE(check(state,bad,step)==Outcome::Unexpected);
            bad=filled;bad.actor=kJason;REQUIRE(check(state,bad,step)==Outcome::Unexpected);
            bad=filled;bad.bagSlot=garage::indexSlot(1);REQUIRE(check(state,bad,step)==Outcome::Unexpected);
            bad=filled;bad.quantities[t3]++;REQUIRE(check(state,bad,step)==Outcome::Unexpected);
            bad=filled;bad.otherBags[garage::indexSlot(1)]=filled.guid;REQUIRE(check(state,bad,step)==Outcome::Unexpected);
            bad=filled;bad.inventory=6;REQUIRE(check(state,bad,step)==Outcome::Unexpected);
            bad=filled;bad.carrier.words[3]=23;REQUIRE(check(state,bad,step)==Outcome::Unexpected);
            if(j){bad=filled;bad.guid.words[2]=42;REQUIRE(check(state,bad,step)==Outcome::Unexpected);}
            state=filled;
        }
        REQUIRE(marked(state)==amount);REQUIRE(bundles<=20);
    }
    for(int bad:{-180,0,1,20000,71999,72180,2000000})REQUIRE(Plan(bad).count==0);
    Bag all{};all.quantities={{t5,1},{t4,1},{t3,1},{t2,1},{t1,1}};
    REQUIRE(marked(all)==6840);
    garage::Car c{};c.size=2;
    REQUIRE(c.vacant()==0);
    c.slots[garage::indexSlot(0)].words[0]=99;REQUIRE(c.vacant()==1);
    c.slots[garage::indexSlot(1)].words[0]=12;REQUIRE(c.vacant()==-1);
}
static void lawChecks(){
    using namespace records;
    for(float x:{-100.f,-71.f,-70.f,-41.f,-40.f,-12.3f,-11.f,-10.f,0.f,10.f}){
        State original{x,0,id[band(x)]};REQUIRE(original.valid());
        for(int i=0;i<5;++i){
            State dest=toTier(original,i);REQUIRE(dest.valid());REQUIRE(dest.tier()==i);
            if(i==4)REQUIRE(dest.score==x);
        }
    }
    State invalid{1000.f,0,7};REQUIRE(!invalid.valid());REQUIRE(!toTier(invalid,2).valid());
    State inconsistent{0.f,0,2};REQUIRE(!inconsistent.valid());
}
static void menuChecks(){
    using namespace astral;
    REQUIRE(!open&&!ready&&!buffs.active()&&!trunk.job.busy);
    REQUIRE(opens[prefs.key]==VK_F4&&prefs.pad&&prefs.right);
    REQUIRE(!cam.running()&&!grid&&!bars&&!showSpeed&&!showCoords&&sky<0&&speed==3);
    buildRows(0);syncList();
    REQUIRE(options.size()==byId.size());REQUIRE(visible.size()==12);
    REQUIRE(current()->id=="search");
    for(auto& opt:options){
        REQUIRE(!opt.id.empty()&&!opt.name.empty()&&!opt.help.empty());
        REQUIRE(pages.count(opt.parent)==1);
        if(opt.kind==Kind::Link)REQUIRE(pages.count(opt.dest)==1&&!pages[opt.dest].name.empty());
        if(opt.id.starts_with("v.")||opt.id=="placebag"||opt.id=="raise"||opt.id=="lower"||opt.id=="undo"||opt.id=="unpinall")REQUIRE(opt.confirm);
    }
    for(const auto& id:prefs.pins)REQUIRE(byId.count(id)==1);
    for(const auto& page:pages){
        for(int scale:{0,1,2}){
            prefs.scale=scale;
            here=page.first;syncList();panel.refresh();
            REQUIRE(panel.end+.127f*panel.s<1.0f);
            REQUIRE(panel.x>=0&&panel.r<=1.0f);
            if(!visible.empty()){
                pages[here].cursor=0;shift(-1);
                REQUIRE(pages[here].cursor==int(visible.size())-1);
                shift(1);REQUIRE(pages[here].cursor==0);
                shift(10);REQUIRE(pages[here].cursor==std::min(10,int(visible.size())-1));
            }
        }
    }
    here="home";syncList();go("search");
    for(char c:string("growler"))addChar(c);
    REQUIRE(current()&&current()->id=="v.growler");
    select();REQUIRE(ask=="v.growler");back();REQUIRE(ask.empty()&&here=="search");
    back();REQUIRE(here=="home");
    go("record");pages[here].cursor=3;syncList();select();REQUIRE(ask=="raise");
    shift(1);REQUIRE(ask.empty());select();REQUIRE(ask=="lower");back();
    REQUIRE(ask.empty());REQUIRE(!trunk.job.busy&&!trunk.prepared);
    REQUIRE(GetModuleHandleW(L"ViceHook.dll")==nullptr);
    std::printf("Menu: %zu static entries across %zu pages, without runtime catalog items.\n",options.size(),pages.size());
}
int main(){
    REQUIRE(GetModuleHandleW(L"ViceHook.dll")==nullptr);
    inventoryChecks();lawChecks();menuChecks();
    std::printf("%d checks passed. No ViceHook DLL was loaded.\n",checked);
}


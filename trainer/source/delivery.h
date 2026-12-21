#pragma once
#include "garage.h"
#include "law.h"
namespace cargo {
using namespace stash;
using garage::Target;
struct Bundle { uint32_t item=0; int n=0; };
constexpr uint32_t items[]={t2,t3,t4,t5};
constexpr int prices[]={3600,900,360,180};
constexpr int amounts[]={180,360,900,1800,3600,9000,19980,20160,36000,54000,72000};
constexpr int usual=6;
struct Plan {
    int dollars=0;
    std::array<Bundle,5> steps{};
    int count=0;
    constexpr explicit Plan(int amount){
        if(amount<180||amount>72000||amount%180)return;
        steps[0]={satchel,1};
        int left=amount,total=0;
        count=1;
        for(int i=0;i<4;++i){
            int n=left/prices[i];
            if(n){steps[count++]={items[i],n};total+=n;left-=prices[i]*n;}
        }
        if(left||total>20){count=0;return;}
        dollars=amount;
    }
};
constexpr Plan standard(amounts[usual]);
static_assert(standard.count==4 && standard.steps[1].n==5 && standard.steps[2].n==2 && standard.steps[3].item==t5 && standard.steps[3].n==1);
static_assert(Plan(20000).count==0 && Plan(72000).count==2);
static_assert([](){for(int x:amounts)if(Plan(x).dollars!=x)return false;return true;}());
inline int64_t marked(const Bag& b){
    int64_t n=1800*b.count(t1);for(int i=0;i<4;++i)n+=prices[i]*b.count(items[i]);
    return n;
}
enum class Outcome {Waiting,Ok,Unexpected};
inline Outcome check(const Bag& before,const Bag& after,Bundle step){
    if(!before.sameCarrier(after))return Outcome::Unexpected;
    if(before.unchanged(after))return Outcome::Waiting;
    if(step.item==satchel)return before.emptySlot()&&after.guid.valid()&&after.type==satchel&&after.quantities.empty()?Outcome::Ok:Outcome::Unexpected;
    if(!before.sameBag(after)||before.type!=satchel||!before.guid.valid())return Outcome::Unexpected;
    auto result=before.quantities; result[step.item]+=step.n;
    return after.quantities==result?Outcome::Ok:Outcome::Unexpected;
}
// A single request can be in flight. A timeout, changed carrier, competing operation
// or other mismatch stops all writes for this session. No implicit retry or deletion.
struct Job {
    Target target{}; Bag prior{}; Plan plan{0};
    bool busy=false,locked=false,waiting=false,complete=false;
    int index=0; ULONGLONG since=0;
    const char* result=nullptr;
    void finish(const char* reason,bool success=false){
        result=reason;busy=false;complete=success;if(!success)locked=true;
        char s[300];snprintf(s,sizeof s,"ASTRAL cargo | %s | vehicle %08x slot %d | requested %d | verified %lld | %d/%d operations",
            reason,target.model,target.index+1,plan.dollars,static_cast<long long>(marked(prior)),index,plan.count);logLine(s);
    }
    const char* begin(const Target& t,const Bag& snapshot,int amount){
        if(locked||busy)return "Cargo unavailable this session";
        if(!snapshot.emptySlot()||!snapshot.quantities.empty())return "Slot occupied";
        if(!records::free(snapshot.ped))return "Wait for free roam";
        plan=Plan(amount);if(!plan.count)return "Invalid marked bill total";
        Bag fresh{};if(auto e=garage::read(t,fresh))return e;
        if(!snapshot.unchanged(fresh))return "Slot changed. Inspect it first.";
        target=t;prior=fresh;busy=true;waiting=false;complete=false;result=nullptr;index=0;return nullptr;
    }
    void tick(){
        if(!busy)return;
        if(!records::free(prior.ped))return finish("Character unavailable. Inspect cargo.");
        Bag next{};if(auto e=garage::read(target,next))return finish(e);
        if(waiting){
            auto outcome=check(prior,next,plan.steps[index]);
            if(outcome==Outcome::Unexpected)return finish("Contents changed. Inspect cargo.");
            if(outcome==Outcome::Waiting){
                if(GetTickCount64()-since>3000)return finish("No confirmation. Inspect cargo.");
                return;
            }
            waiting=false;prior=next;
            if(++index==plan.count){
                if(marked(next)!=plan.dollars)return finish("Total unconfirmed. Inspect cargo.");
                return finish("Marked bills verified",true);
            }
        }
        if(!prior.unchanged(next))return finish("Slot changed. Inspect cargo.");
        auto step=plan.steps[index];
        if(submitLoot(next,step.item,step.n)!=SubmitResult::Queued)return finish("Request declined. Inspect cargo.");
        waiting=true;since=GetTickCount64();
    }
};
}

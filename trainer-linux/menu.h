#pragma once
#include "effects.h"
#include "places.h"
#include "trunk.h"
namespace astral {
enum class Kind { Link,Action,Toggle,Range,Info };
using Text=std::function<string()>;
using Tap=std::function<void()>;
using Adjust=std::function<void(int)>;
struct Row {
    string parent,id,name,help,dest;
    Kind kind=Kind::Action;
    Text value{};
    Tap apply{};
    Adjust adjust{};
    bool confirm=false;
};
struct Page {string name;int cursor=0,scroll=0;vector<int> rows;};
vector<Row> options;
std::map<string,Page> pages;
std::map<string,int> byId;
string here="home",searchTerm,ask;
vector<string> trail;
vector<int> visible;
bool open=false,sorting=false,padLast=false;
Tick deadline=0;
int owner=0,claim=0;
void buildRows(int plugins);
void dropAsk(){ask.clear();trunk.prepared=false;deadline=0;}
void page(string id,string title){pages[id].name=std::move(title);}
void add(Row r){
    // Keep unavailable actions out of search and favourites too.
    if(pv::unsupported(r.id,r.parent)){
        r.kind=Kind::Info;r.apply={};r.adjust={};r.confirm=false;r.dest.clear();
        r.value=[](){return "Unavailable";};
        r.help="This action needs Windows-only services or more Linux validation.";
    }
    if(byId.count(r.id)){log("Duplicate command "+r.id);return;}
    int i=int(options.size());
    byId.emplace(r.id,i);pages[r.parent].rows.push_back(i);options.push_back(std::move(r));
}
void link(string p,string id,string name,string dest,string help,Text value={}){
    add({p,id,name,help,dest,Kind::Link,value});
}
void button(string p,string id,string name,string help,Tap apply,bool protect=false,Text read={}){
    add({p,id,name,help,"",Kind::Action,read,apply,{},protect});
}
void line(string p,string id,string name,string help,Text read={}){
    add({p,id,name,help,"",Kind::Info,read});
}
void slider(string p,string id,string name,string help,Text value,Adjust adjust,Tap apply={}){
    add({p,id,name,help,"",Kind::Range,value,apply,adjust});
}
void toggle(string p,string id,string name,string help,std::function<bool()> get,Tap apply){
    add({p,id,name,help,"",Kind::Toggle,[get](){return get()?"On":"Off";},apply});
}
bool canPin(const Row& r){return r.kind!=Kind::Info&&r.id!="search"&&r.id!="pins"&&r.id!="unpinall"&&r.id!="placebag";}
int perPage(){return prefs.scale==2?10:12;}
void syncList(){
    visible.clear();auto& pg=pages[here];
    if(here=="pins"){
        for(const auto& id:prefs.pins)if(byId.count(id)&&canPin(options[byId[id]]))visible.push_back(byId[id]);
    }else if(here=="search"){
        string q=upper(searchTerm);
        for(int i=0;i<int(options.size());++i){
            const auto& row=options[i];
            if(row.kind==Kind::Info||row.id=="search"||row.id=="placebag")continue;
            if(q.empty()||upper(row.name+" "+pages[row.parent].name+" "+row.id).find(q)!=string::npos)visible.push_back(i);
        }
    }else visible=pg.rows;
    pg.cursor=std::clamp(pg.cursor,0,std::max(0,int(visible.size())-1));
    pg.scroll=std::clamp(pg.scroll,0,std::max(0,int(visible.size())-perPage()));
    if(pg.cursor<pg.scroll)pg.scroll=pg.cursor;
    if(pg.cursor>=pg.scroll+perPage())pg.scroll=pg.cursor-perPage()+1;
}
const Row* current(){
    const int i=pages[here].cursor;
    return i>=0&&i<int(visible.size())?&options[visible[i]]:nullptr;
}
void go(string to,bool push=true){
    if(!pages.count(to))return warn("Page unavailable");
    dropAsk();sorting=false;
    if(push&&here!=to){
        auto p=std::find(trail.begin(),trail.end(),to);
        if(p!=trail.end())trail.erase(p,trail.end());
        else if(trail.size()<16)trail.push_back(here);
    }
    here=to;
    if(to=="stash")trunk.scan(true);
    if(to=="scene")fleet.compact();
    if(to=="record"&&actor>=0)profile=actor;
    if(to=="search")searchTerm.clear();
    if(to=="clock"&&ready){hour=std::clamp(CLOCK::GET_CLOCK_HOURS(),0,23);minute=std::clamp(CLOCK::GET_CLOCK_MINUTES(),0,59);}
    syncList();
}
void back(){
    if(!ask.empty()){dropAsk();return;}
    if(sorting){sorting=false;return;}
    if(trail.empty()){closeMenu();return;}
    auto p=trail.back();trail.pop_back();go(p,false);
}
void shift(int delta){
    dropAsk();if(visible.empty())return;
    auto& pg=pages[here];const int n=int(visible.size());
    int next=std::abs(delta)==1?cycle(pg.cursor,delta,n):std::clamp(pg.cursor+delta,0,n-1);
    if(here=="pins"&&sorting&&next!=pg.cursor){
        auto a=std::find(prefs.pins.begin(),prefs.pins.end(),options[visible[pg.cursor]].id);
        auto b=std::find(prefs.pins.begin(),prefs.pins.end(),options[visible[next]].id);
        if(a!=prefs.pins.end()&&b!=prefs.pins.end()){std::iter_swap(a,b);prefs.save();}
    }
    pg.cursor=next;syncList();
}
void pin(){
    dropAsk();auto r=current();if(!r||!canPin(*r))return;
    auto old=std::find(prefs.pins.begin(),prefs.pins.end(),r->id);
    if(old!=prefs.pins.end()){prefs.pins.erase(old);tell("Removed from Favourites",false,1250);}
    else if(prefs.pins.size()>=48)return warn("Favourites is full");
    else {prefs.pins.push_back(r->id);tell("Pinned  •  "+r->name,false,1250);}
    prefs.save();syncList();
}
void select(int direction=0){
    auto r=current();if(!r)return;
    if(sorting){if(!direction)sorting=false;return;}
    if(direction){
        dropAsk();
        if(r->adjust)r->adjust(direction);
        else if(r->kind==Kind::Toggle&&r->apply)r->apply();
        else if(here=="pins"&&r->kind==Kind::Action){sorting=true;shift(direction);sorting=false;}
        return;
    }
    if(r->kind==Kind::Link){go(r->dest);return;}
    if(r->kind==Kind::Info)return;
    if(r->confirm&&(ask!=r->id||now>deadline)){
        dropAsk();
        if(r->id=="placebag"){auto e=trunk.prepare();if(!e.empty())return warn(e);}
        ask=r->id;deadline=now+5500;hintUntil=0;return;
    }
    if(!r->apply&&r->adjust){r->adjust(1);return;}
    if(r->apply){
        if(ask==r->id)ask.clear();
        if(trunk.job.busy){dropAsk();return warn("Wait for the current request");}
        log("Select "+r->id);
        r->apply();
    }
    dropAsk();syncList();
}
void addChar(char c){
    if(here!="search"||searchTerm.size()>=30)return;
    if(c==' '||std::isalnum(static_cast<unsigned char>(c))||c=='-'){
        searchTerm+=c;pages[here].cursor=0;dropAsk();syncList();
    }
}
void closeMenu(){
    if(owner>0)inputOwnerPop(owner);
    owner=0;open=false;sorting=false;dropAsk();searchTerm.clear();syncList();
}
void showMenu(){
    if(open){closeMenu();return;}
    if(!ready){warn("Open ASTRAL in free roam");return;}
    char currentOwner[105]{};
    if(inputOwnerTop(currentOwner,sizeof currentOwner)>0){warn("Close the other menu first");return;}
    u32 mask=VH_BLOCK_KEYBOARD|VH_BLOCK_PAD_NAV|(prefs.pointer?VH_BLOCK_MOUSE_POINTER:0);
    owner=inputOwnerPush(module,"ASTRAL",mask);
    if(owner<=0){owner=0;warn("Menu input unavailable");return;}
    open=true;hintUntil=0;
    if(options.empty()){
        buildRows(getPluginCount());
        log(fmt("%zu commands / %zu pages",options.size(),pages.size()));
    }
    if(here=="stash")trunk.scan();
    if(here=="scene")fleet.compact();
    syncList();
}
void keyClaim(){
    if(claim>0)inputRelease(claim);
    claim=inputClaim(module,"ASTRAL",&opens[prefs.key],1,"Toggle trainer");
}
}

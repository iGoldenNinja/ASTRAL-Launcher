#pragma once
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0A00
#include "natives.h"
#include "delivery.h"
#include "models.h"
#include "catalogue.h"
#include <cstdarg>
#include <fstream>
#include <functional>
#include <filesystem>
#include <set>
#include <sstream>
#include <deque>
#include <charconv>
#include <cctype>
#include <iterator>
namespace astral {
using std::string; using std::vector; using std::to_string;
using u32=uint32_t;using Tick=ULONGLONG;
namespace fs=std::filesystem;
HMODULE module{};
Tick now=0,hintUntil=0;
string notice;
bool failure=false,ready=false;
int actor=-1,stars=-1;
Ped player{};Vehicle vehicle{};
string fmt(const char* f,...){
    char out[512]{};va_list a;va_start(a,f);vsnprintf(out,sizeof(out),f,a);va_end(a);return out;
}
void log(string s){logLine(("ASTRAL | "+s).c_str());}
void tell(string msg,bool warn=false,int ms=3150){
    notice=std::move(msg);failure=warn;hintUntil=GetTickCount64()+ms;log(notice);
}
void warn(string msg){tell(std::move(msg),true);}
int cycle(int value,int delta,int count){return count>0?((value+delta)%count+count)%count:0;}
string currency(long long v){
    auto s=to_string(v);
    for(int i=static_cast<int>(s.size())-3;i>0;i-=3)s.insert(i,",");
    return "$"+s;
}
string upper(string s){for(char& c:s)c=static_cast<char>(std::toupper(static_cast<unsigned char>(c)));return s;}
string display(string s){if(!s.empty())s[0]=static_cast<char>(std::toupper(static_cast<unsigned char>(s.front())));return s;}
bool exists(Entity e){return e.valid()&&ENTITY::DOES_ENTITY_EXIST(e);}
bool playing(){return ready&&records::free(player);}
fs::path folder;
constexpr int opens[]={VK_F4,VK_INSERT,VK_F2,VK_F3};
constexpr const char* labels[]={"F4","Insert","F2","F3"};
struct Prefs {
    bool day=false,right=true,pointer=true,pad=true,metric=false;
    int key=0,scale=1;
    vector<string> pins={"stash","clear","record","repair","heal","waypoint","spawn","skies","time"};
    bool pinned(const string& id)const{return std::find(pins.begin(),pins.end(),id)!=pins.end();}
    bool dirOK()const{
        auto attr=GetFileAttributesW(folder.c_str());
        return attr!=INVALID_FILE_ATTRIBUTES&&(attr&FILE_ATTRIBUTE_DIRECTORY)&&!(attr&FILE_ATTRIBUTE_REPARSE_POINT);
    }
    void save(){
        if(!dirOK())return warn("Menu preferences directory unavailable");
        auto temp=folder/(L"preferences."+std::to_wstring(GetCurrentProcessId())+L".tmp"),target=folder/L"preferences.txt";
        auto attrs=GetFileAttributesW(target.c_str());
        if(attrs!=INVALID_FILE_ATTRIBUTES&&(attrs&(FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_DIRECTORY)))return warn("Preferences file unavailable");
        std::ostringstream o;
        o<<"Astral1 "<<day<<" "<<right<<" "<<pointer<<" "<<pad<<" "<<metric<<" "<<key<<" "<<scale<<"\n";
        for(const auto& x:pins)o<<x<<'\n';
        const auto raw=o.str();
        HANDLE file=CreateFileW(temp.c_str(),GENERIC_WRITE,0,nullptr,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(file==INVALID_HANDLE_VALUE)return warn("Could not save menu preferences");
        DWORD written=0;
        const bool ok=WriteFile(file,raw.data(),static_cast<DWORD>(raw.size()),&written,nullptr)&&written==raw.size()&&FlushFileBuffers(file);
        CloseHandle(file);
        if(!ok||!MoveFileExW(temp.c_str(),target.c_str(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH)){
            DeleteFileW(temp.c_str());warn("Could not save menu preferences");
        }
    }
    void read(){
        if(!dirOK())return;
        auto target=folder/L"preferences.txt";
        auto attrs=GetFileAttributesW(target.c_str());
        if(attrs==INVALID_FILE_ATTRIBUTES||(attrs&(FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_DIRECTORY)))return;
        std::ifstream input(target,std::ios::binary);if(!input)return;
        char buf[5200]{};
        input.read(buf,sizeof buf);
        if(input.gcount()<1||input.gcount()>=static_cast<std::streamsize>(sizeof buf))return;
        std::istringstream in(string(buf,static_cast<size_t>(input.gcount())));string sig;
        Prefs tmp{};
        if(!(in>>sig>>tmp.day>>tmp.right>>tmp.pointer>>tmp.pad>>tmp.metric>>tmp.key>>tmp.scale)||sig!="Astral1"||tmp.key<0||tmp.key>3||tmp.scale<0||tmp.scale>2)return;
        tmp.pins.clear();
        string s;
        while(tmp.pins.size()<48&&in>>s)if(s.size()<90&&s.find_first_not_of("0123456789abcdefghijklmnopqrstuvwxyz._-")==string::npos&&!tmp.pinned(s))tmp.pins.push_back(s);
        *this=tmp;
    }
} prefs;
void refresh(){
    player=vh::invoke<Ped>(stash::kPlayerPed);
    ready=records::free(player);
    actor=ready?records::active(player):-1;
    stars=ready?records::wanted(player):-1;
    vehicle=ready?PED::GET_VEHICLE_PED_IS_USING(player,FALSE):Vehicle{};
    if(!exists(vehicle))vehicle={};
}
bool driving(){
    return playing()&&exists(vehicle)&&PED::GET_VEHICLE_PED_IS_USING(player,FALSE)==vehicle &&
            VEHICLE::GET_PED_IN_VEHICLE_SEAT(vehicle,-1)==player;
}
void keyClaim();
void closeMenu();
}

#pragma once
#include "camera.h"
namespace astral {
void buildRows(int plugins){
    options.reserve(600);
    findGear();
    page("home","Main menu");page("pins","Favourites");page("search","Search");
    page("player","Player");page("car","Vehicle");page("kit","Weapons");
    page("move","Teleport");page("world","World");page("scene","Spooner");
    page("cam","Camera");page("mods","Plugins");page("prefs","Settings");
    page("record","Criminal record");page("stash","Stash bags");page("wanted","Wanted level");
    page("paint","ASTRAL Customs");page("spawn","Vehicle spawner");page("guns","Armory");
    page("skies","Weather");page("clock","Time");page("keys","Controls");
    link("home","search","Search","search","Find any command, item or vehicle by name.",[]{return "Ctrl + F";});
    link("home","pins","Favourites","pins","Your pinned actions and live controls. Use Tab or Y to pin a new one.",[]{return to_string(prefs.pins.size());});
    link("home","player","Player","player","Health, wanted level, criminal records and personal effects.",[]{return actor>=0?records::name[actor]:"";});
    link("home","car","Vehicle","car","Repair, customize, spawn and manage personal storage.");
    link("home","stash","Stash bags","stash","Place marked bills in a free trunk slot or carry a new bag.",[]{return currency(trunk.total());});
    link("home","kit","Weapons","kit","Browse the armory, refill ammunition and manage reloads.");
    link("home","move","Teleport","move","Use a nearby waypoint, save a position or return to your last stop.");
    link("home","world","World","world","Set the time, weather and game speed.");
    link("home","scene","Spooner","scene","Set up and position vehicles created with ASTRAL.");
    link("home","cam","Camera","cam","Detached camera, cinema bars and composition guides.");
    link("home","mods","Plugins","mods","Check the local mod runtime and loaded plugins.");
    link("home","prefs","Settings","prefs","Change the theme, menu size, position and controls.");
    button("player","clear","Clear wanted level","Clear the current pursuit. Leaves both criminal records unchanged.",[]{wanted(0);},false,[]{return stars>0?fmt("%d stars",stars):"Clear";});
    link("player","wanted","Wanted level","wanted","Choose a wanted level or keep stars clear.");
    link("player","record","Criminal record","record","Raise or lower each character’s record and restore your previous score.");
    link("player","mybags","Stash bags","stash","Choose a free character or personal vehicle slot.");
    button("player","heal","Restore health","Refill health and stamina and clean up blood.",[]{healed();},false,[]{return ready?fmt("%d / %d",ENTITY::GET_ENTITY_HEALTH(player),ENTITY::GET_ENTITY_MAX_HEALTH(player,FALSE)):"";});
    auto buff=[](string p,string id,string name,string help,bool& value){
        bool* b=&value;toggle(p,id,name,help,[b]{return *b;},[b]{buffs.set(*b);});
    };
    buff("player","god","God mode","Protect this character from damage until switched off.",buffs.god);
    buff("player","sprint","Infinite stamina","Keep stamina topped up on this character.",buffs.sprint);
    buff("player","hide","Invisibility","Hide your character visually. NPCs may still react.",buffs.hidden);
    buff("player","nostars","Never wanted","Clear new stars while you play as this character.",buffs.noStars);
    button("player","clean","Clean character","Remove visible blood.",[]{if(playing()){PED::CLEAR_PED_BLOOD_DAMAGE(player);tell("Character cleaned");}});
    button("wanted","cleanstars","Clear all stars","End the current pursuit.",[]{wanted(0);});
    slider("wanted","stars","Target stars","Select the number of stars, then use Apply.",[]{return to_string(want);},[](int d){want=cycle(want-1,d,5)+1;});
    button("wanted","setstars","Apply wanted level","Start a pursuit with the selected number of stars.",[]{if(buffs.noStars)return warn("Turn off Never wanted first");wanted(want);},true,[]{return fmt("%d / 5",want);});
    buff("wanted","avoid","Never wanted","Keep the current character clear of wanted stars.",buffs.noStars);
    slider("record","who","Character","Choose whose record to edit. Switching here affects only the selection.",[]{return records::name[profile];},[](int d){profile=cycle(profile,d,2);});
    line("record","rank","Current record","Professional, Hardened, Violent, Psycho, Irredeemable.",[]{auto s=records::obtain(profile);return s.valid()?records::label[s.tier()]:"Unavailable";});
    line("record","points","Temperament","The game stores a lower score for a more serious criminal record.",[]{auto s=records::obtain(profile);return s.valid()?fmt("%.2f",s.score):"—";});
    auto change=[](string id,string n,string h,int d){
        button("record",id,n,h,[d]{changeRecord(d);},true,[d]()->string{
            auto s=records::obtain(profile);
            if(!s.valid())return "—";
            int i=s.tier()+d;
            if(!d)return history[profile].ours?fmt("%.2f",history[profile].initial.score):"—";
            return i>=0&&i<5?records::label[i]:"Limit";
        });
    };
    change("raise","Raise record","Increase criminal severity by one tier. This can affect story progress.",1);
    change("lower","Lower record","Reduce criminal severity by one tier. This can affect story progress.",-1);
    change("undo","Restore original","Restore this character’s exact pre-edit score if the game has left it unchanged.",0);
    slider("stash","carrier","Destination","Select a personal vehicle or On person. Carried bags may disappear on reload.",[]{return trunk.targetName();},[](int d){
        trunk.pick=cycle(trunk.pick,d,int(trunk.cars.size())+1);trunk.scan();
    });
    line("stash","capacity","Storage","Only a vacant slot is eligible. Check the trunk and save after delivery.",[]{return trunk.summary;});
    slider("stash","quantity","Marked bills","Pick a total made from whole marked-bill bundles. Bank and wallet balances stay separate.",[]{return currency(trunk.total());},[](int d){trunk.preset=cycle(trunk.preset,d,int(std::size(cargo::amounts)));});
    button("stash","placebag","Create stash bag","Use the next empty slot only. Save in game after delivery.",[]{trunk.create();},true,[]{return currency(trunk.total());});
    button("stash","inspect","Check contents","Read the current number of occupied slots and the marked-bill total.",[]{trunk.inspect();});
    button("stash","rescan","Refresh vehicles","Read the personal garage for the current character.",[]{trunk.scan(true);if(!trunk.reason.empty())warn(trunk.reason);else tell(fmt("%zu personal vehicles",trunk.cars.size()));});
    line("stash","status","Last delivery","If a request was interrupted, inspect the destination before doing anything else.",[]{
        return trunk.job.busy?"Working…":trunk.job.complete?"Verified":trunk.job.locked?"Check cargo":"Ready";});
    link("car","spawn","Vehicle spawner","spawn","Stand still on foot facing a clear road. Adjust offsets under Spooner.");
    link("car","customs","ASTRAL Customs","paint","Select a paint slot and preview the nearest factory color.");
    link("car","vehiclebags","Personal trunks","stash","Create and inspect stash bags in your personal garage.");
    auto svc=[](string id,string label,string help,Service v){button("car",id,label,help,[v]{service(v);});};
    svc("repair","Repair vehicle","Repair the vehicle you are driving.",Service::Fix);
    svc("wash","Wash vehicle","Remove dirt from the current vehicle.",Service::Wash);
    svc("tires","Fix tires","Repair damaged tires.",Service::Tyres);
    svc("motor","Start engine","Turn the engine on.",Service::Motor);
    svc("motoroff","Stop engine","Turn the engine off.",Service::Stop);
    svc("doors","Close doors","Shut the doors of the vehicle you are driving.",Service::Close);
    toggle("car","protect","Vehicle god mode","Protect the current vehicle while you drive.",[]{return protectedCar.valid();},[]{service(Service::Guard);});
    toggle("car","speedo","Speedometer","Show your speed when the menu is closed.",[]{return showSpeed;},[]{showSpeed=!showSpeed;});
    slider("paint","finish","Color","Choose from the ASTRAL palette.",[]{return swatches[paint].name;},[](int d){paint=cycle(paint,d,int(std::size(swatches)));});
    slider("paint","slot","Paint slot","Slot 1 is the body. Other slots depend on the car.",[]{return paintSlot==1?"1  •  Body":to_string(paintSlot);},[](int d){paintSlot=cycle(paintSlot-1,d,5)+1;});
    line("paint","nearest","Factory match","Closest available in-game paint color.",[]{u32 col=0;return paintNearest(paintSlot,swatches[paint].rgb,nullptr,&col,nullptr)?fmt("#%06X",col):"—";});
    button("paint","respray","Apply paint","This changes the vehicle’s paint and may persist when saved.",[]{service(Service::Paint);},true);
    std::map<string,string> groups;
    for(auto& m:models::catalog){
        if(!road(m.group))continue;
        if(!groups.count(m.group)){
            string id="class"+to_string(groups.size());groups.emplace(m.group,id);page(id,m.group);
            link("spawn",id,m.group,id,"Choose a vehicle to create in a clear area.",[id](){return to_string(pages[id].rows.size());});
        }
        button(groups[m.group],"v."+string(m.name),display(m.name),string(m.group)+"  •  Park on a clear road ahead. Adjust placement under Spooner.",[m]{fleet.create(m);},true);
    }
    link("spawn","arrange","Placement","scene","Adjust the spawn distance, angle and side offset.");
    link("kit","armory","Armory","guns","Only equipment recognized by this game is shown.",[]{return to_string(validGear.size());});
    button("kit","refill","Refill current ammo","Ask the game to refill the equipped weapon.",[]{
        if(!playing()||!WEAPON::_REFILL_AMMO_IN_CURRENT_PED_WEAPON(player))return warn("Equip a compatible weapon first");
        tell("Ammunition refilled");});
    buff("kit","clip","No reload","Keep rounds in your active magazine.",buffs.noReload);
    std::map<string,int> duplicate;
    for(auto g:validGear){
        int n=++duplicate[g.name];
        button("guns",fmt("w.%08x",g.hash),string(g.name)+(n==1?"":" "+to_string(n)),"Request this item in story mode. The game may decline if there is no room.",[g]{requestGear(g);},true,[g](){return ready&&WEAPON::HAS_PED_GOT_WEAPON(player,g.hash,0,FALSE)?"Owned":"";});
    }
    button("move","waypoint","Waypoint","Stand still on foot. Only loaded, dry ground within 350 m is eligible.",[]{travel.waypoint();});
    slider("move","distance","Step distance","Set a short forward jump in meters.",[]{return fmt("%d m",travel.hop);},[](int d){travel.hop=std::clamp(travel.hop+5*d,5,60);});
    button("move","forward","Step forward","On foot, face open, dry ground. Buildings or occupied spots can block a jump.",[]{travel.forward();});
    button("move","back","Return","Go back to the start of the last successful jump.",[]{
        if(travel.back)travel.warp(*travel.back,true);else warn("No return point yet");});
    slider("move","bookmark","Position slot","Choose one of five in-session positions.",[]{return fmt("%d  •  %s",travel.choice+1,travel.bookmarks[travel.choice]?"Saved":"Free");},[](int d){travel.choice=cycle(travel.choice,d,5);});
    button("move","mark","Save position","Remember where you are for this session.",[]{travel.mark();},true);
    button("move","visit","Visit saved position","Travel to a saved position that is still within range.",[]{auto& b=travel.bookmarks[travel.choice];if(b)travel.warp(*b,true);else warn("Save a position first");});
    toggle("move","coords","Coordinates","Display world coordinates with the menu closed.",[]{return showCoords;},[]{showCoords=!showCoords;});
    link("world","time","Time","clock","Set a time of day or hold the current hour.",[]{return ready?fmt("%02d:%02d",CLOCK::GET_CLOCK_HOURS(),CLOCK::GET_CLOCK_MINUTES()):"—";});
    link("world","skies","Weather","skies","Choose a sky or return control to the game.",[]{return sky<0?"Natural":library::skies[sky].title;});
    slider("world","rate","Game speed","Select the speed of the world. Choose 100% for normal play.",[]{return fmt("%d%%",int(rates[speed]*100+.5f));},[](int d){speed=std::clamp(speed+d,0,3);MISC::SET_TIME_SCALE(rates[speed]);});
    button("world","normal","Restore world","Release the clock and weather and set normal game speed.",[]{
        weather(-1);if(frozen)CLOCK::PAUSE_CLOCK(FALSE,FALSE);frozen=false;speed=3;MISC::SET_TIME_SCALE(1);tell("World controls released");});
    slider("clock","hour","Hour","Select the hour, then apply the time.",[]{return fmt("%02d",hour);},[](int d){hour=cycle(hour,d,24);});
    slider("clock","minute","Minute","Select the minute, then apply the time.",[]{return fmt("%02d",minute);},[](int d){minute=cycle(minute,d*5,60);});
    button("clock","clockset","Apply time","Apply the selected hour and minute.",[]{setTime(hour,minute);},false,[]{return fmt("%02d:%02d",hour,minute);});
    toggle("clock","holdtime","Freeze clock","Stop or resume the passage of time.",[]{return frozen;},[]{frozen=!frozen;CLOCK::PAUSE_CLOCK(frozen,FALSE);});
    for(int t:{6,12,19,22,0})button("clock","clock"+to_string(t),t==6?"Sunrise":t==12?"Noon":t==19?"Sunset":t==22?"Night":"Midnight","Jump to this time of day.",[t]{setTime(t,0);},false,[t]{return fmt("%02d:00",t);});
    button("skies","natural","Natural cycle","Release the weather override.",[]{weather(-1);tell("Weather released");});
    for(int i=0;i<int(std::size(library::skies));++i)button("skies","sky"+to_string(i),library::skies[i].title,"Override weather until released or the game closes.",[i]{weather(i);},false,[i](){return sky==i?"Active":"";});
    link("scene","make","Spawn vehicle","spawn","Create a vehicle at the selected placement.");
    slider("scene","ahead","Forward offset","Distance from your position in meters.",[]{return fmt("%d m",fleet.forward);},[](int d){fleet.forward=std::clamp(fleet.forward+d,6,28);});
    slider("scene","side","Side offset","Move the placement left or right in meters.",[]{return fmt("%+d m",fleet.lateral);},[](int d){fleet.lateral=std::clamp(fleet.lateral+d,-18,18);});
    slider("scene","angle","Heading","Relative to your character in 15 degree steps.",[]{return fmt("%d°",int(std::round(fleet.yaw*57.29577951f)));},[](int d){fleet.yaw=std::remainder(fleet.yaw+float(d)*.2617993878f,6.283185307f);});
    slider("scene","pick","Scene vehicle","Only ASTRAL-created vehicles can be selected.",[]{return fleet.selected().valid()?fleet.cars[fleet.pick].label:"None";},[](int d){fleet.compact();fleet.pick=cycle(fleet.pick,d,int(fleet.cars.size()));});
    button("scene","place","Move to placement","Position the selected empty car on a clear surface.",[]{fleet.modify(0);},true);
    button("scene","align","Apply heading","Apply the relative heading to the selected empty car.",[]{fleet.modify(1);},true);
    button("scene","polish","Detail vehicle","Wash and repair the selected scene car.",[]{fleet.modify(3);});
    button("scene","retire","Release vehicle","Remove this car from the editor and return it to game management.",[]{fleet.modify(2);},true);
    button("cam","fly","Free camera","Stop on foot. WASD to move, arrows to look, Q/E for height, Esc to exit.",[]{cam.start();});
    slider("cam","fov","Field of view","Set the free camera’s lens before starting.",[]{return fmt("%d°",cam.fov);},[](int d){cam.fov=std::clamp(cam.fov+d*2,30,100);});
    slider("cam","flyrate","Camera speed","Travel speed in meters per second. Hold Shift to boost.",[]{return fmt("%.0f m/s",cam.rate);},[](int d){cam.rate=std::clamp(cam.rate+float(d),1.f,12.f);});
    toggle("cam","grid","Rule of thirds","Display composition guides with the menu closed.",[]{return grid;},[]{grid=!grid;});
    toggle("cam","bars","Cinema bars","Add letterboxing without changing render settings.",[]{return bars;},[]{bars=!bars;});
    line("mods","runtime","ViceHook","Verified local runtime. Automatic update checks are disabled in this kit.",[]{return "0.28.1";});
    line("mods","story","Mode","Loaded from the private mod directory. The original shortcut is unchanged.",[]{return "Story";});
    line("mods","game","Game build","Only the verified title version is accepted.",[]{return "1.0.2.1";});
    for(int i=0;i<plugins&&i<12;i++){
        char file[120]{};u32 error=0;getPluginInfo(i,file,sizeof file,&error);
        line("mods","mod"+to_string(i),file[0]?file:"Local add-on","Local plugin status from ViceHook.",[error](){return error?"Error":"Loaded";});
    }
    link("prefs","keys","Controls","keys","Keyboard, controller and mouse shortcuts.",[]{return labels[prefs.key];});
    toggle("prefs","light","Day theme","Switch between sunset and moonlit waterfronts.",[]{return prefs.day;},[]{prefs.day=!prefs.day;prefs.save();});
    toggle("prefs","sidepanel","Right side","Keep the menu clear of the performance overlay on the left.",[]{return prefs.right;},[]{prefs.right=!prefs.right;prefs.save();});
    slider("prefs","scale","Menu size","Change menu and text scale.",[]{return prefs.scale==0?"Compact":prefs.scale==1?"Standard":"Large";},[](int d){prefs.scale=cycle(prefs.scale,d,3);prefs.save();syncList();});
    toggle("prefs","metric","Metric speed","Use kilometers per hour on the speedometer.",[]{return prefs.metric;},[]{prefs.metric=!prefs.metric;prefs.save();});
    button("prefs","release","Turn off effects","Release temporary effects and camera guides. Edits to items, records and vehicles remain.",[]{resetEffects();bars=grid=false;tell("Temporary effects off");});
    button("prefs","unpinall","Clear favourites","Remove all pinned shortcuts from this menu.",[]{prefs.pins.clear();prefs.save();tell("Favourites cleared");},true);
    button("prefs","defaults","Reset menu","Restore the original theme, controls and pinned actions.",[]{prefs=Prefs{};prefs.save();keyClaim();tell("Preferences restored");},true);
    slider("keys","bind","Open key","F4 avoids VODKA’s F7 and F11 bindings. Escape also closes the menu.",[]{return labels[prefs.key];},[](int d){prefs.key=cycle(prefs.key,d,int(std::size(opens)));prefs.save();keyClaim();});
    toggle("keys","pad","Controller shortcut","Hold RB or R1, then tap D-pad Down.",[]{return prefs.pad;},[]{prefs.pad=!prefs.pad;prefs.save();});
    toggle("keys","pointer","Mouse controls","Click to select, right-click to go back, wheel to move. Applies next open.",[]{return prefs.pointer;},[]{prefs.pointer=!prefs.pointer;prefs.save();});
    line("keys","keys1","Navigate","Use arrows, numpad 8/2/4/6 or the D-pad. Left and right change values.",[]{return "D-pad";});
    line("keys","keys2","Select / Back","Enter and Backspace, numpad 5 and 0, or Cross and Circle.",[]{return "A / B";});
    line("keys","keys3","Pin favourite","Tab or controller X or Y. Inside Favourites, Shift + arrows or controller X reorders.",[]{return "Tab";});
    line("keys","keys4","Jump 10","Page Up and Page Down or LB and RB.",[]{return "PgUp / PgDn";});
    line("keys","keys5","Search","Type to filter. Backspace removes a letter and Escape returns.",[]{return "Ctrl + F";});
}
}

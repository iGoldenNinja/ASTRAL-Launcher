#pragma once
#include "rows.h"
namespace astral {
struct Colors {
    u32 panel,base,edge,fg,muted,accent,raised,ok,rail,dim;
};
constexpr Colors moon={0x181527f8,0x121020fc,0x403955ff,0xf9f7ffff,0xc1bad9ff,0xcdb6ffff,0x2b2541ff,0x73edceff,0xbd8af9ff,0x9388b4ff};
constexpr Colors dawn={0xf7f8fcfa,0xeeeefff9,0xdad4eaff,0x161522ff,0x53496aff,0x773ba1ff,0xe7defbff,0x016958ff,0x8d3dc6ff,0x72668aff};
int art[2]={-1,-1},body=0,semibold=0,bold=0,icons=0;
void loadArt(){
    body=createFont("Segoe UI",400,FALSE);
    semibold=createFont("Segoe UI",600,FALSE);
    bold=createFont("Segoe UI",700,FALSE);
    icons=createFont("Segoe MDL2 Assets",400,FALSE);
    art[0]=createTexture("Astral/Night.png");art[1]=createTexture("Astral/Day.png");
    if(art[0]>=0&&art[1]>=0)preloadTextures(art,2);
    log(fmt("Artwork %d / %d   Fonts %d %d %d %d",art[0],art[1],body,semibold,bold,icons));
}
void box(float x,float y,float w,float h,u32 color,float radius=0){
    if(radius>0)drawGradient(x,y,w,h,color,color,1,radius,0);
    else drawRect(x,y,w,h,color);
}
void tx(string s,float x,float y,float size,u32 color,int align=0,int font=-1,float maxWidth=0){
    if(s.empty())return;
    if(font==-1)font=body;
    if(maxWidth>0){
        float w=getTextWidthFont(s.c_str(),size,font);
        if(w>maxWidth)size*=std::max(.79f,maxWidth/w);
        if(w*.79f>maxWidth){
            while(!s.empty()&&getTextWidthFont((s+"…").c_str(),size,font)>maxWidth){
                auto k=s.size()-1;while(k>0&&(s[k]&0xc0)==0x80)--k;s.resize(k);
            }s+="…";
        }
    }
    drawTextFont(s.c_str(),x,y,size,color,align,font);
}
void chevron(float x,float y,float s,u32 col,bool back=false){
    float k=(back?-1:1)*.00225f*s;
    drawLine(x-k*.62f,y-.004f*s,x+k*.65f,y,.0018f*s,col);
    drawLine(x+k*.65f,y,x-k*.62f,y+.004f*s,.0018f*s,col);
}
struct Bounds {
    float x,y,w,h,start,s,head,r,center,end;
    void refresh(){
        s=prefs.scale==0?.90f:prefs.scale==1?1.f:1.115f;
        w=.226f*s;head=w*.44444f;h=.036f*s;
        x=prefs.right?1.f-.036f-w:.036f;y=prefs.right?.148f:(prefs.scale==0?.128f:.101f);
        r=x+w;center=x+w*.5f;
        start=y+head+.043f*s;
        end=start+float(std::max(1,std::min(int(visible.size()),perPage())))*h;
    }
} panel;
VhMouse cursor{};
Tick pointerUntil=0;
const char* glyph(const string& id){
    if(id=="search")return "\uE721";if(id=="pins")return "\uE734";
    if(id=="player")return "\uE77B";if(id=="car")return "\uE804";
    if(id=="stash")return "\uE821";if(id=="kit")return "\uE7B8";
    if(id=="move")return "\uE707";if(id=="world")return "\uE774";
    if(id=="scene")return "\uE81E";if(id=="cam")return "\uE722";
    if(id=="mods")return "\uE74C";if(id=="prefs")return "\uE713";return "\uE8A7";
}
void narration(string text,float x,float y,float w,float s,u32 col){
    string word,ln;int i=0;
    std::istringstream ss(text);
    while(ss>>word){
        auto trial=ln.empty()?word:ln+" "+word;
        if(!ln.empty()&&getTextWidthFont(trial.c_str(),.0154f*s,body)>w&&i==0){
            tx(ln,x,y,.0154f*s,col,0,body,w);++i;ln=word;
        }else ln=trial;
    }
    tx(ln,x,y+i*.0205f*s,.0154f*s,col,0,body,w);
}
void displayMenu(){
    const auto& c=prefs.day?dawn:moon;
    panel.refresh();
    const float x=panel.x,y=panel.y,s=panel.s,w=panel.w,xr=panel.r,m=panel.center;
    auto& pg=pages[here];const auto row=current();
    const int count=int(visible.size()),num=std::min(count,perPage());
    const float head=panel.head,start=panel.start,base=panel.end,footer=base+.037f*s;
    if(ask.size()&&now>deadline)dropAsk();
    const bool yes=!ask.empty();
    const bool home=here=="home",fav=here=="pins",find=here=="search";
    const float left=x+.0103f*s,right=xr-.0105f*s;
    box(x-.001f*s,y+.003f*s,w+.002f*s,footer-y+.003f*s,0x09061236,.012f*s);
    box(x,y+head-.002f*s,w,footer-y-head+.002f*s,c.panel);
    box(x,y+head+.001f*s,w,.042f*s,c.base);
    if(art[prefs.day]>=0)drawImage(art[prefs.day],x,y,w,head,1.f);
    else{drawGradient(x,y,w,head,0x281b4aff,0x744ea6ff,1,.007f*s,0);tx("A S T R A L",m,y+.029f*s,.034f*s,0xffffffff,1,bold);}
    drawGradient(x,y+head-.001f*s,w,.002f*s,0xbb78eaff,0x7272f6ff,1,0,0);
    float a=y+head+.0095f*s;
    if(find){
        tx("\uE721",left,a+.003f*s,.016f*s,c.accent,0,icons);
        tx(searchTerm.empty()?"Type to search…":searchTerm+"|",left+.015f*s,a,.0182f*s,c.fg,0,semibold,w-.061f*s);
        tx(to_string(count),right,a+.002f*s,.0156f*s,c.muted,2,semibold);
    }else{
        if(!home)chevron(left+.001f*s,a+.013f*s,1.1f*s,c.accent,true);
        tx(fav&&sorting?"REORDER":upper(pg.name),home?left:left+.011f*s,a+.001f*s,.0165f*s,c.accent,0,bold,w-.07f*s);
        tx(count?fmt("%02d  /  %02d",pg.cursor+1,count):"0",right,a+.001f*s,.0159f*s,c.muted,2,semibold);
    }
    for(int index=0;index<num;index++){
        int j=pg.scroll+index;
        const auto& r=options[visible[j]];
        const bool hot=pg.cursor==j,armed=hot&&yes;
        float top=start+float(index)*panel.h,cy=top+panel.h*.5f;
        u32 ink=hot?0xffffffff:c.fg,sub=hot?0xf4ebffff:c.muted;
        if(hot){
            drawGradient(x+.0026f*s,top+.001f*s,w-.0052f*s,panel.h-.002f*s,armed?0x9f4272ff:0x7650caff,armed?0x934587ff:0x5c58e5ff,1,.006f*s,0);
            box(x+.0032f*s,top+.008f*s,.00155f*s,panel.h-.016f*s,0xe8d3ffff,.0012f*s);
        }
        float lx=left,rx=right;
        if(home){
            tx(glyph(r.id),left+.004f*s,cy-.0081f*s,.0167f*s,hot?ink:c.accent,1,icons);
            lx+=.0177f*s;
        }
        if(r.kind==Kind::Link){chevron(rx-.001f*s,cy,s,hot?ink:c.dim);rx-=.011f*s;}
        string val=armed?"Confirm":r.value?r.value():"";
        if(r.kind==Kind::Toggle){
            bool on=val=="On";
            box(rx-.0178f*s,cy-.0081f*s,.0178f*s,.0162f*s,on?(hot?0x40dbbcff:0x7760e7ff):(hot?0x453c94ff:0x676180ff),.008f*s);
            box(rx-(on?.00785f:.01645f)*s,cy-.0058f*s,.00655f*s,.0116f*s,0xffffffff,.0058f*s);
            rx-=.022f*s;val.clear();
        }
        if(r.kind==Kind::Range){chevron(rx-.001f*s,cy,.88f*s,sub);rx-=.008f*s;}
        if(!val.empty()){
            const float maxW=std::min(w*.53f,xr-lx-.060f*s);
            auto font=armed?bold:semibold;
            tx(val,rx,cy-.0105f*s,.0156f*s,armed?0xffedc8ff:sub,2,font,maxW);
            rx-=std::min(maxW,getTextWidthFont(val.c_str(),.0156f*s,font))+.006f*s;
        }
        if(r.kind==Kind::Range){chevron(rx-.0015f*s,cy,.88f*s,sub,true);rx-=.008f*s;}
        if(fav&&!armed&&rx-lx>.142f*s){
            string origin=pages[r.parent].name;
            tx(origin,rx,cy-.009f*s,.0131f*s,sub,2,body,.045f*s);rx-=.051f*s;
        }else if(find&&val.empty()&&!armed){
            tx(pages[r.parent].name,rx,cy-.009f*s,.0131f*s,sub,2,body,.055f*s);rx-=.06f*s;
        }
        tx(r.name,lx,cy-.01195f*s,.0179f*s,r.kind==Kind::Info?sub:ink,0,hot?bold:semibold,rx-lx-.001f*s);
    }
    if(!num)tx(fav?"Press Tab on an option to pin it":"No matches",m,start+.006f*s,.017f*s,c.muted,1,body);
    if(count>perPage()){
        const float track=base-start;
        box(xr-.0021f*s,start,.0013f*s,track,c.edge);
        box(xr-.0021f*s,start+track*float(pg.scroll)/float(count),.0013f*s,track*float(num)/float(count),c.rail,.0005f*s);
    }
    box(x,base,w,.037f*s,c.base);box(x,base,w,.0009f*s,c.edge);
    const bool sony=padLast&&getPadKind()==VH_PAD_PLAYSTATION;
    const char* key=padLast?(sony?"Cross":"A"):"Enter";
    auto action=yes?"Confirm":sorting?"Drop":row&&row->kind==Kind::Range?"Change":"Select";
    tx(string(key)+"  "+action,left,base+.008f*s,.0147f*s,c.fg,0,semibold);
    tx(padLast?(sony?"Circle  Back":"B  Back"):home?string(labels[prefs.key])+"  Close":"Backspace  Back",right,base+.008f*s,.0147f*s,c.fg,2,semibold);
    for(int i:{-1,1}){
        float ya=base+.0185f*s+float(i)*.0062f*s;
        for(float t:{-1.f,1.f})drawLine(m+t*.0028f*s,ya-float(i)*.0032f*s,m,ya,.0015f*s,c.accent);
    }
    float helpY=footer+.0072f*s;
    box(x,helpY,w,.083f*s,c.base,.008f*s);
    string title=row?row->name:"Search",help=row?row->help:"Try a different search term.";
    bool message=now<hintUntil&&!notice.empty();
    if(message){title=failure?"Check": "ASTRAL";help=notice;}
    else if(yes){
        title="Confirm  •  "+row->name;help="Select again to apply. Go back to cancel.";
        if(ask=="placebag")help=currency(trunk.total())+" in marked bills  •  "+trunk.selected+(trunk.held.vehicleTarget()?fmt("  •  Slot %d",trunk.held.index+1):"  •  May reset on load");
        if(ask=="raise"||ask=="lower"||ask=="undo")help=string(records::name[profile])+"  •  "+row->value()+". Select again to apply.";
    }else if(sorting){title="Reorder";help="Move with Up and Down. Select to drop.";}
    tx(title,left,helpY+.0075f*s,.0158f*s,message&&failure?0xf486a9ff:c.accent,0,bold,w-.091f*s);
    if(row&&canPin(*row)&&!yes&&!message){
        string hint=sorting?"Move":(padLast?(sony?"Triangle  ":"Y  "):"Tab  ")+string(prefs.pinned(row->id)?"Unpin":"Pin");
        tx(hint,right,helpY+.0085f*s,.014f*s,c.muted,2,semibold);
    }
    narration(help,left,helpY+.032f*s,w-.0206f*s,s,c.fg);
    if(prefs.pointer&&cursor.inside&&pointerUntil>now){
        float p[]={cursor.x,cursor.y,cursor.x+.0087f,cursor.y+.016f,cursor.x+.0035f,cursor.y+.015f,cursor.x,cursor.y+.021f};
        drawPoly(p,4,0xffffffff);drawLine(cursor.x,cursor.y,cursor.x+.0087f,cursor.y+.016f,.0012f,0x1a142aff);
    }
}
void drawHud(){
    if(ready&&bars){box(0,0,1,.122f,0x000000ff);box(0,.878f,1,.122f,0x000000ff);}
    if(ready&&grid&&!open)for(float n:{1.f/3.f,2.f/3.f}){
        box(n,0,.0007f,1,0xffffff86);box(0,n,1,.001f,0xffffff86);
    }
    if(open){displayMenu();return;}
    if(ready&&showSpeed&&vehicle.valid()){
        const auto v=ENTITY::GET_ENTITY_SPEED(vehicle)*(prefs.metric?3.6f:2.2369363f);
        box(.868f,.817f,.104f,.058f,0x151322e8,.012f);
        tx(fmt("%03.0f",v),.884f,.820f,.036f,0xffffffff,0,bold);
        tx(prefs.metric?"KM/H":"MPH",.961f,.838f,.017f,0xd4beffff,2,semibold);
    }
    if(ready&&showCoords){
        auto p=where(player);
        box(.403f,.881f,.194f,.035f,0x151322e8,.009f);
        tx(fmt("X %.1f   Y %.1f   Z %.1f",p.x,p.y,p.z),.5f,.887f,.0161f,0xf4ebffff,1,semibold,.18f);
    }
    if(now<hintUntil&&!notice.empty()){
        float w=std::clamp(getTextWidthFont(notice.c_str(),.0173f,semibold)+.039f,.155f,.44f);
        float x=.5f-w*.5f;
        drawGradient(x,.053f,w,.048f,0x1d182ff5,0x292244f5,1,.011f,0);
        box(x+.009f,.069f,.009f,.016f,failure?0xff96b8ff:0xc693e4ff,.008f);
        tx(notice,x+.024f,.065f,.0173f,0xf5efffff,0,semibold,w-.034f);
    }
}
}

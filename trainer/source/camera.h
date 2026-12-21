#pragma once
#include "menu.h"
namespace astral {
bool grid=false,bars=false;
bool keyState[256]{};
struct Camera {
    int id=-1,control=0,fov=58;
    float pitch=0,heading=0,rate=4.f;
    Vector3 pos{},anchor{};
    bool deg=false;
    Tick last=0,started=0;
    bool running()const{return id>=0;}
    void stop(){
        if(!running())return;
        if(control>0)inputOwnerPop(control);control=0;
        if(CAM::DOES_CAM_EXIST(id)){
            CAM::SET_CAM_ACTIVE(id,FALSE);CAM::DESTROY_CAM(id,FALSE);
        }
        CAM::RENDER_SCRIPT_CAMS(FALSE,FALSE,0,TRUE,FALSE,0);
        id=-1;
    }
    void put(){
        float factor=deg?57.29577951f:1.f;
        CAM::SET_CAM_COORD(id,pos,FALSE);
        CAM::SET_CAM_ROT(id,point(pitch*factor,0,heading*factor),2,FALSE);
        CAM::SET_CAM_FOV(id,float(fov));
    }
    void start(){
        if(!playing()||!CAM::IS_GAMEPLAY_CAM_RENDERING()||vehicle.valid()||ENTITY::GET_ENTITY_SPEED(player)>1.5f)
            return warn("Stop on foot in the normal game view");
        pos=CAM::GET_GAMEPLAY_CAM_COORD();Vector3 rot=CAM::GET_GAMEPLAY_CAM_ROT(2);
        if(!sane(pos)||!sane(rot))return warn("Camera unavailable");
        anchor=pos;
        Vector3 subject=where(player);
        auto fit=[&](float a){return -std::sin(a)*(subject.x-pos.x)+std::cos(a)*(subject.y-pos.y);};
        deg=std::abs(rot.z)>6.29f||std::abs(rot.x)>1.65f||fit(rot.z*.017453293f)>fit(rot.z)+.1f;
        heading=deg?rot.z*.017453293f:rot.z;pitch=deg?rot.x*.017453293f:rot.x;
        id=CAM::CREATE_CAMERA(garage::key("default_scripted_camera"),FALSE);
        if(id<0||!CAM::DOES_CAM_EXIST(id)){id=-1;return warn("Script camera unavailable");}
        CAM::SET_CAM_ACTIVE(id,TRUE);put();CAM::RENDER_SCRIPT_CAMS(TRUE,FALSE,0,TRUE,FALSE,0);
        closeMenu();control=inputOwnerPush(module,"ASTRAL Camera",VH_BLOCK_KEYBOARD|VH_BLOCK_PAD_NAV|VH_BLOCK_MOUSE_POINTER);
        if(control<=0){stop();return warn("Camera controls unavailable");}
        started=last=now;
        tell("WASD move  •  Arrows look  •  Q/E height  •  Esc exit",false,5100);
    }
    void tick(const VhPad& pad){
        if(!running())return;
        if(!ready||!inputOwnerIsTop(control)||!CAM::DOES_CAM_EXIST(id)||now-started>300000||dist(anchor,where(player))>35.f){
            stop();return;
        }
        if(now>started+750&&!CAM::IS_CAM_RENDERING(id)&&dist(CAM::GET_FINAL_RENDERED_CAM_COORD(),pos)>1.8f){
            stop();warn("Game retained the camera");return;
        }
        float dt=std::min(.08f,float(now-last)*.001f);last=now;
        int up=(pad.buttons&1)?1:0,down=(pad.buttons&2)?1:0,left=(pad.buttons&4)?1:0,right=(pad.buttons&8)?1:0;
        float f=float(keyState['W']-keyState['S']+up-down),r=float(keyState['D']-keyState['A']+right-left);
        float z=float(keyState['E']-keyState['Q']);
        pitch=std::clamp(pitch+dt*float(keyState[VK_UP]-keyState[VK_DOWN]),-1.49f,1.49f);
        heading+=dt*1.5f*float(keyState[VK_LEFT]-keyState[VK_RIGHT]);
        float v=dt*rate*(keyState[VK_SHIFT]?2.5f:1.f);
        auto q=pos;
        q.x+=v*(r*std::cos(heading)-f*std::sin(heading)*std::cos(pitch));
        q.y+=v*(r*std::sin(heading)+f*std::cos(heading)*std::cos(pitch));
        q.z+=v*(z+f*std::sin(pitch));
        if(dist(q,anchor)<48.f)pos=q;
        put();
    }
} cam;
}

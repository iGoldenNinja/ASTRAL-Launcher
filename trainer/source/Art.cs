// ASTRAL • waterfront, procedural art, no game assets.
using System;
using System.IO;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Collections.Generic;
class Artwork{
 static Graphics g; static Random r; static bool sun;
 static float U(){return (float)r.NextDouble();}
 static float F(float a,float b){return a+(b-a)*U();}
 static Color C(int rgb,int a=255){return Color.FromArgb(Math.Max(0,Math.Min(255,a)),(rgb>>16)&255,(rgb>>8)&255,rgb&255);}
 static Color T(int night,int day,int alpha=255){return C(sun?day:night,alpha);}
 static void Rect(float x,float y,float w,float h,Color c){using(var b=new SolidBrush(c))g.FillRectangle(b,x,y,w,h);}
 static void Line(float x,float y,float xx,float yy,float pen,Color c){using(var p=new Pen(c,pen))g.DrawLine(p,x,y,xx,yy);}
 static void Disc(float x,float y,float rad,Color c){using(var b=new SolidBrush(c))g.FillEllipse(b,x-rad,y-rad,2*rad,2*rad);}
 static void Gra(float x,float y,float w,float h,Color from,Color to,bool hor=false){using(var b=new LinearGradientBrush(new RectangleF(x,y,w,h),from,to,hor?0:90))g.FillRectangle(b,x,y,w,h);}
 static void Poly(Color c,params float[] pos){var a=new PointF[pos.Length/2];for(int i=0;i<a.Length;i++)a[i]=new PointF(pos[2*i],pos[2*i+1]);using(var b=new SolidBrush(c))g.FillPolygon(b,a);}
 static void Glow(float x,float y,float radius,Color color){
   using(var path=new GraphicsPath()){path.AddEllipse(x-radius,y-radius,radius*2,radius*2);
   using(var brush=new PathGradientBrush(path)){brush.CenterColor=color;brush.SurroundColors=new[]{Color.FromArgb(0,color)};g.FillPath(brush,path);}}
 }
 static void Palm(float x,float y,float scale,int flip){
    GraphicsState s=g.Save();g.TranslateTransform(x,y);g.ScaleTransform(scale*flip,scale);
    var dark=T(0x0a0b27,0x312440);
    using(var path=new GraphicsPath()){
       path.AddBezier(44f,160f,32f,80f,2f,25f,-2f,1f);
       path.AddBezier(3f,0f,17f,45f,50f,101f,56f,160f);
       using(var b=new SolidBrush(dark))g.FillPath(b,path);
    }
    for(int side=-1;side<=1;side+=2){
      for(int f=0;f<6;f++){
         float wid=F(46,78)*(float)Math.Cos((f-2.5)*0.33), h=F(12,24), end=(f-2.2f)*15f + F(-3f,3f);
         float prev=0, py=0;
         for(int i=0;i<=42;i++){
            float u=i/42f, dx=wid*u*side,dy=-h*4f*u*(1f-u)+end*u;
            float leaf=(float)Math.Sin(Math.PI*(.06f+.94f*u))*F(7,15);
            float glint=F(0,2);
            Line(prev,py,dx,dy,2f*(1.05f-u)+.22f,dark);
            Poly(dark,dx,dy-1,dx+side*(3+leaf*(.40f+u)),dy+leaf+glint,dx+side*2,dy);
            if(i%4==0)Line(dx,dy,dx+side*2,dy+.5f,.55f,T(0x9f6897,0xe9796b,135));
            prev=dx;py=dy;
         }
      }
    }
    g.Restore(s);
 }
 static void Star(float x,float y,float s,Color c){
   Poly(c,x,y-s,x+s*.25f,y-s*.25f,x+s,y,x+s*.25f,y+s*.25f,x,y+s,x-s*.25f,y+s*.25f,x-s,y,x-s*.25f,y-s*.25f);
 }
 static void City(){
   Gra(-2,-2,604,117,T(0x171337,0xa78cdc),T(0x7154b8,0xffb99b));
   Gra(-2,65,604,50,T(0x743eaa,0xfc8987,0),T(0xf288b5,0xffdda2));
   Glow(460,76,138,T(0xc378ff,0xffbe77,170));
   for(int i=0;i<255;i++){float x=U()*600,y=U()*87,s=F(.15f,.72f);if(!sun)Disc(x,y,s,C(0xe4e6ff,r.Next(85,232)));}
   if(!sun){Star(131,22,2.1f,C(0xf8ddff));Star(315,8,1.4f,C(0xc7d6ff));Star(507,46,1.5f,C(0xffddff));}
   Glow(439,56,59,T(0xffd6d4,0xffe8a0,205));Disc(439,56,sun?28:19,T(0xffded7,0xffdf9d));
   if(!sun)for(int i=0;i<18;i++){float a=6.28f*U(),len=F(2,16);Disc(439+len*(float)Math.Cos(a),56+len*(float)Math.Sin(a),F(1,3),C(0x9088c3,r.Next(16,46)));}
   for(int i=0;i<12;i++){
      float xx=F(30,580),yy=F(24,92);
      var cloud=T(0x6b5bc0,0xffead4,r.Next(50,125));
      for(int n=0;n<8;n++){float x=xx+F(-20,20), y=yy+F(-3,3);using(var b=new SolidBrush(cloud))g.FillEllipse(b,x,y,F(15,63),F(.8f,2.6f));}
   }
   for(int layer=0;layer<3;layer++){
     for(float x=-3;x<602;){
        float w=F(5+layer*3,12+layer*4);
        float hi=F(8,33)+17*(float)Math.Sin(x/39f)+19*(float)Math.Cos(x/26f);
        if(x>138 && x<391)hi*=.35f;
        if(layer==1 && ((x>460 && x<550)||(x>60 && x<100)))hi+=F(9,42);
        hi=Math.Max(6,hi);
        float y=113-hi;
        var face=layer==0?T(0x7861b8,0xe48b95):layer==1?T(0x2d2a70,0x9168a6):T(0x191d50,0x604c8c);
        Rect(x,y,w,hi+2,face);
        Rect(x,y,w*.24f,hi+2,T(0x131235,0x473f76,115));
        if(hi>26){
           Rect(x+w*.18f,y-2.5f,w*.59f,3,face);
           if(U()>.6f){Line(x+w/2,y-8,x+w/2,y,.65f,face);Disc(x+w/2,y-8,.7f,C(0xff6a9d));}
           if(layer>=1){var edge=U()>.49f?T(0xff89dc,0xffca85):T(0x7cb8ff,0xffada4);
             Rect(x+w-1,y,1,hi*.58f,edge);Rect(x,y,w,.9f,edge);}
        }
        for(float wy=y+2;wy<112;wy+=3.1f)for(float wx=x+1.3f;wx<x+w-1.8f;wx+=2.65f){
          if(U()>.55f)Rect(wx,wy,1.4f,1.15f,U()>.25f?T(0xffce95,0xffc68e,r.Next(110,240)):T(0xb09ffa,0xffe9ce,164));
        }
        x+=w+F(.5f,2.8f);
     }
   }
   Gra(-2,113,604,45,T(0x6650a4,0xf2beaa),T(0x161431,0x7d63a3));
   for(int i=0;i<4200;i++){
     float xx=F(-5,601),yy=F(113,153),w=F(.5f,9);
     var light=U()>.5f?T(0xed91d4,0xffeacb,104):T(0x11112c,0x9565a7,107);
     if(Math.Abs(xx-438)<16+F(-3,7))light=T(0xf8cafb,0xffecb3,140);
     Rect(xx,yy,w,F(.18f,.89f),light);
   }
   for(int i=0;i<116;i++){
      float x=F(0,600),y=F(109,114);var color=U()>.5?C(0xffbb8b):T(0xff8abd,0xffdd99);
      Glow(x,y,4,Color.FromArgb(185,color));Disc(x,y,.72f,color);
      for(int n=0;n<9;n++) Rect(x+F(-1,1),F(114,132),F(.45f,2f),.58f,Color.FromArgb(143,color));
   }
   Gra(0,0,600,158,T(0x080420,0x190d3b,38),T(0x120c31,0x250e28,5));
   Palm(13,28,.92f,1);Palm(60,75,.60f,1);Palm(555,20,1.06f,1);Palm(512,77,.67f,1);
   Gra(0,112,600,40,T(0x141025,0x28214e,0),T(0x141025,0x28214e,160));
   Glow(296,72,168,T(0x201744,0x4d275e,170));
 }
 static GraphicsPath Aster(float x,float y,float r) {
    var a = new GraphicsPath();a.AddPolygon(new PointF[]{
      new PointF(x,y-r),new PointF(x+r*.25f,y-r*.25f),new PointF(x+r,y),new PointF(x+r*.25f,y+r*.25f),
      new PointF(x,y+r),new PointF(x-r*.25f,y+r*.25f),new PointF(x-r,y),new PointF(x-r*.25f,y-r*.25f)});
    return a;
 }
 static void Mark(){
    Glow(300,66,164,T(0x150d38,0x441445,148));
    using(var sparkle=Aster(300,33,16)){
       using(var fill=new LinearGradientBrush(new RectangleF(281,16,37,34),C(0xffe8ff),C(0xcf8cff),78))g.FillPath(fill,sparkle);
    }
    const string label="ASTRAL";
    using(var type=new FontFamily("Segoe UI")){
       for(int i=0;i<6;i++){
          using(var p=new GraphicsPath()){
             p.AddString(label[i].ToString(),type,(int)FontStyle.Bold,51,new PointF(0,0),StringFormat.GenericTypographic);
             RectangleF b=p.GetBounds();float x=300+(i-2.5f)*46;
             using(var m=new Matrix()){
                m.Translate(x-b.X-b.Width*.5f,75-b.Y-b.Height*.5f+2);
                p.Transform(m);for(int n=4;n>0;n--)using(var pen=new Pen(C(0x17102a,30),n*2f)){pen.LineJoin=LineJoin.Round; g.DrawPath(pen,p);}
                m.Reset();m.Translate(0,-2);p.Transform(m);
             }
             using(var fill=new LinearGradientBrush(new RectangleF(155,54,290,42),C(0xffffff),C(0xf9ebff),90))g.FillPath(fill,p);
          }
       }
    }
    Gra(256,104,39,.95f,C(0xffefff,0),C(0xffe2ff,238),true);
    Gra(305,104,39,.95f,C(0xffe2ff,238),C(0xffefff,0),true);
    using(var p=Aster(300,104.5f,3.1f))g.FillPath(Brushes.White,p);
 }
 static void Icon(string path){
    using(var b=new Bitmap(256,256,PixelFormat.Format32bppArgb)){
       using(g=Graphics.FromImage(b)){
          g.SmoothingMode=SmoothingMode.AntiAlias;
          using(var p=new GraphicsPath()){
             p.AddArc(6,6,110,110,180,90);p.AddArc(140,6,110,110,270,90);p.AddArc(140,140,110,110,0,90);p.AddArc(6,140,110,110,90,90);p.CloseFigure();
             g.SetClip(p);Gra(0,0,256,256,C(0x34215b),C(0x131024));Glow(128,105,159,C(0x9f5dce,80));
             g.ResetClip();
             using(var pen=new Pen(C(0xd9baff,125),4))g.DrawPath(pen,p);
             using(var star=Aster(128,128,99)){
                using(var br=new LinearGradientBrush(new RectangleF(22,22,217,217),C(0xffc9fc),C(0x7d70ff),81))g.FillPath(br,star);
             }
             using(var star=Aster(190,64,22))g.FillPath(Brushes.White,star);
          }
       }
       using(var bytes=new MemoryStream()){
          b.Save(bytes,ImageFormat.Png);using(var o=new BinaryWriter(File.Create(path))){
            o.Write((ushort)0);o.Write((ushort)1);o.Write((ushort)1);o.Write((int)0);o.Write((ushort)1);o.Write((ushort)32);
            o.Write((int)bytes.Length);o.Write(22);o.Write(bytes.ToArray());
          }
       }
    }
 }
 static void Main(string[] args){
    Icon(Path.Combine(args[0],"Astral.ico"));
    foreach(bool isDay in new []{false,true}){
       sun=isDay;r=new Random(33);
       using(var bmp=new Bitmap(1800,450,PixelFormat.Format32bppArgb)){
         using(g=Graphics.FromImage(bmp)){
            g.SmoothingMode=SmoothingMode.AntiAlias;g.ScaleTransform(3,3);
            var path=new GraphicsPath();
            path.AddArc(0,0,38,38,180,90);path.AddArc(562,0,38,38,270,90);path.AddLine(600,151,0,151);path.CloseFigure();
            g.SetClip(path); City();Mark();
         }
         bmp.Save(Path.Combine(args[0],sun?"Day.png":"Night.png"),ImageFormat.Png);
       }
    }
 }
}

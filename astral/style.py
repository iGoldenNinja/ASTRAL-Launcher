"""Rendering, brand palette and GTK controls shared across the pages."""
from __future__ import annotations
from functools import lru_cache
import ctypes
import gi
import cairo
import math

gi.require_version("Gtk","3.0")
gi.require_version("Gdk","3.0")
gi.require_version("GdkPixbuf","2.0")
from gi.repository import Gtk, Gdk, GdkPixbuf, Pango

from . import payload
from .core import ROOT


def font():
    try:
        fc = ctypes.CDLL("libfontconfig.so.1")
        fc.FcConfigGetCurrent.restype = ctypes.c_void_p
        fc.FcConfigAppFontAddFile.argtypes = (ctypes.c_void_p, ctypes.c_char_p)
        fc.FcConfigAppFontAddFile(fc.FcConfigGetCurrent(), bytes(payload.verified("assets/Inter-Latin.ttf")))
    except (OSError,AttributeError):
        pass


def css(night):
    if night:
        bg,panel,soft,ink,muted,line = "#12111f","#1b192b","#28253c","#f7f6ff","#bdb8d2","#363249"
        accent,tint,select,dark = "#cca5ff","#a560ef","#33254b","#19172a"
    else:
        bg,panel,soft,ink,muted,line = "#f4f7f5","#ffffff","#efeef7","#0a0f0c","#535269","#dedee6"
        accent,tint,select,dark = "#7640ae","#9955c4","#f3eaff","#f8f8fb"
    return f"""
    window.astral, .page, .viewport {{ background-color:{bg}; color:{ink}; }}
    .astral, .astral button, .astral label, .astral entry, .astral combobox {{ font-family:Inter, sans-serif; font-size:14px; }}
    .astral label {{ color:{ink}; }}
    .astral .muted {{ color:{muted}; }}
    .astral .note {{ font-size:13px; color:{muted}; }}
    .astral .tiny {{ font-size:12px; color:{muted}; }}
    .astral headerbar.astral-top {{ background-image:none; background-color:{panel}; border:0; border-bottom:1px solid {line};
                    padding:0 19px; min-height:70px; box-shadow:none; }}
    .astral headerbar.astral-top button.titlebutton {{ color:{ink}; background-color:transparent; background-image:none;
                           border:none;box-shadow:none; min-height:28px;min-width:28px; }}
    .astral headerbar.astral-top button.titlebutton:hover {{ background-color:{soft}; }}
    .astral headerbar.astral-top button.close:hover {{ background-color:#bd4064; color:white; }}
    .astral .wordmark {{ font-size:20px; font-weight:800; letter-spacing:5px; }}
    .astral .version {{ font-size:11px; font-weight:600; letter-spacing:1.3px; color:{muted}; }}
    .astral .action, .astral .nav, .astral .engine, .astral .stat, .astral .ghost, .astral .mode {{
       color:{ink}; background-image:none;box-shadow:none; text-shadow:none; border:none;
       border-radius:10px; padding:10px 17px; background-color:{soft}; min-height:20px; }}
    .astral button label {{ font-weight:600; }}
    .astral .action:hover, .astral .stat:hover, .astral .ghost:hover, .astral .mode:hover {{ background-color:{select}; }}
    .astral button:focus {{ outline-color:{accent};outline-offset:-3px;outline-width:2px; }}
    .astral button:disabled {{ opacity:0.6; }}
    .astral .nav {{ background-color:transparent; padding:1px 13px 0; min-height:50px; border-radius:0; border-bottom:3px solid transparent; }}
    .astral .nav label {{ color:{muted};font-size:15px; }}
    .astral .nav:hover label, .astral .nav.active label {{ color:{ink}; }}
    .astral .nav.active {{ border-bottom-color:{tint}; }}
    .astral .nav.active label {{ font-weight:700; }}
    .astral progressbar text {{ color:{accent}; font-weight:600; }}
    .astral progressbar trough {{ min-height:7px; border:none; border-radius:6px; background:{select}; }}
    .astral progressbar progress {{ min-height:7px; border:none; border-radius:6px; background:{tint}; }}
    .astral .mode {{ border-radius:22px; padding:7px 15px; background-color:{select}; color:{accent}; }}
    .astral .primary, .astral .primary:hover {{ color:white; background-color:#655ce7; background-image:linear-gradient(to right,#7861ec,#535be2); }}
    .astral .primary:hover {{ background-image:linear-gradient(to right,#9267ec,#655df0); }}
    .astral .primary label, .astral .primary image {{ color:white; font-weight:700; }}
    .astral .play {{ min-width:190px; min-height:42px; border-radius:13px; padding:10px 24px; }}
    .astral .play label {{ font-size:21px; }}
    .astral .ghost {{ color:{muted}; background-color:transparent; padding:8px; }}
    .astral .hero-title {{ font-size:54px; font-weight:800; letter-spacing:-1.7px; }}
    .astral .eyebrow {{ font-size:14px; letter-spacing:1.8px; font-weight:700; color:{accent}; }}
    .astral .badge {{ font-size:16px; font-weight:700; border:1px solid alpha({ink},0.44); border-radius:10px;
                       color:{ink}; padding:6px 11px; background-color:alpha({panel},0.38); }}
    .astral .status {{ font-size:16px; font-weight:500; }}
    .astral .mark {{ color:{tint}; font-size:19px; }}
    .astral .rail {{ background-color:{panel}; border-top:1px solid {line}; }}
    .astral .engine {{ background-color:transparent; border:1px solid {line}; border-radius:13px; padding:12px 20px; }}
    .astral .engine.selected {{ border-color:{tint}; background-color:{select}; }}
    .astral .story-slot {{ background:{panel}; border:1px solid {line}; border-radius:13px; padding:13px 16px; }}
    .astral .story-slot:hover, .astral .story-slot:focus {{ border-color:{tint}; }}
    .astral .story-slot.selected {{ border-color:{tint}; background:{select}; }}
    .astral .story-slot .heading {{ font-size:16px; }}
    .astral .story-slot .slot-name {{ font-size:12px; font-weight:700; color:{accent}; }}
    .astral .story-slot .slot-info {{ font-size:12px; color:{muted}; }}
    .astral .story-slot:disabled {{ opacity:0.63; }}
    .astral .story-hint {{ border-radius:15px; padding:7px 13px; background:alpha({panel},0.94); }}
    .astral .story-hint label {{ color:{accent}; font-size:13px; font-weight:600; }}
    .astral .story-note {{ background:{select}; border-radius:12px; padding:10px 15px; }}
    .astral .engine:hover {{ border-color:{tint}; }}
    .astral .engine:disabled {{ background-color:{dark}; opacity:0.74; border-color:{line}; color:{muted}; }}
    .astral .engine:disabled label {{ color:{muted}; }}
    .astral .engine .note {{ font-weight:500; font-size:13px; }}
    .astral .engine .name {{ font-size:17px; font-weight:700; }}
    .astral .stat {{ background-color:transparent; padding:12px 14px; }}
    .astral .stat .stat-name {{ font-size:13px; font-weight:500; color:{muted}; }}
    .astral .stat .stat-value {{ font-size:16px; font-weight:700; }}
    .astral .rule {{ background-color:{line}; min-width:1px; min-height:1px; }}
    .astral .title {{ font-size:29px; font-weight:800; letter-spacing:-0.6px; }}
    .astral .group {{ font-size:12px; font-weight:800; letter-spacing:1.3px; color:{accent}; }}
    .astral .heading {{ font-size:17px; font-weight:700; }}
    .astral .card {{ background-color:{panel}; border:1px solid {line}; border-radius:15px; padding:18px 21px; }}
    .astral .card.highlight {{ color:{accent}; background-color:{select}; border:1px solid {tint}; }}
    .astral .chip {{ font-size:13px; font-weight:600;color:{accent};background-color:{select};border-radius:9px;padding:6px 12px; }}
    .astral .alert {{ background-color:{select}; border-bottom:1px solid {line}; padding:8px 23px; }}
    .astral .alert.error {{ background-color:{'#49263e' if night else '#fde6ed'}; }}
    .astral .drop {{ color:{accent}; border:2px dashed {tint}; background-color:{select}; border-radius:13px; padding:24px; }}
    .astral .drop label {{ color:{accent}; }}
    .astral combobox button {{ color:{ink};background:{soft};border-color:{line};border-radius:8px;box-shadow:none;text-shadow:none;padding:7px 12px; }}
    .astral combobox cellview {{ color:{ink}; }}
    .astral switch:checked, .astral scale highlight {{ background:{tint}; }}
    .astral scale trough {{ min-height:7px; background:{soft}; border:none; }}
    .astral scale trough highlight {{ min-height:7px; background:{tint}; border:none; }}
    .astral scale {{ padding:12px 7px; }}
    .astral scale slider {{ background:{accent}; border-color:{panel}; }}
    .astral scrollbar, .astral scrolledwindow, .astral viewport {{ border:none; }}
    .astral .icon {{ color:{accent}; }}
    .astral .accent {{ color:{accent}; }}
    .astral .ghost label {{ color:{accent}; }}
    .astral .activity-button {{ background-color:transparent; padding:7px 10px; }}
    .astral .activity-button.sharing {{ background-color:{select}; box-shadow:inset 0 -2px #35ae88; }}
    .astral.activity-pop {{ background-color:{panel}; }}
    .astral .activity-preview {{ background-image:linear-gradient(to right,#221b3d,#34245a);
                                border-radius:14px; padding:14px; }}
    .astral .activity-preview .activity-group {{ font-weight:800; font-size:11px; color:#d6bcff; letter-spacing:1px; }}
    .astral .activity-preview .activity-title {{ font-weight:700; font-size:15px; color:white; }}
    .astral .activity-preview .activity-status {{ font-size:12px; color:#dfd8f7; }}
    .astral .activity-toggle {{ font-weight:600; }}
    """


def style(w, *names):
    ctx = w.get_style_context()
    for group in names:
        for cls in group.split():
            ctx.add_class(cls)
    return w


def pad(widget, x=0, y=0):
    widget.set_margin_start(x)
    widget.set_margin_end(x)
    widget.set_margin_top(y)
    widget.set_margin_bottom(y)
    return widget


def box(*children, vertical=False, gap=0):
    b = Gtk.Box(orientation=Gtk.Orientation.VERTICAL if vertical else Gtk.Orientation.HORIZONTAL,spacing=gap)
    for child in children:
        if child is not None:
            b.pack_start(child, False, False, 0)
    return b


def expand(b, w):
    b.pack_start(w,True,True,0)
    return b


def wrap(text, cls="note", width=58):
    w = label(text, cls)
    w.set_line_wrap(True)
    w.set_line_wrap_mode(Pango.WrapMode.WORD_CHAR)
    w.set_max_width_chars(width)
    return w


def label(text, cls="", align=0):
    return style(Gtk.Label(label=str(text),xalign=align),cls)


def icon(name, size=21, accent=False):
    i = Gtk.Image.new_from_icon_name(name+"-symbolic", Gtk.IconSize.BUTTON)
    i.set_pixel_size(size)
    return style(i,"icon") if accent else i


def button(text, callback, cls="action", glyph="", hint="", size=18):
    w = style(Gtk.Button(),cls)
    parts = box(icon(glyph,size) if glyph else None, label(text) if text else None, gap=10)
    parts.set_halign(Gtk.Align.CENTER)
    w.add(parts)
    w.set_valign(Gtk.Align.CENTER)
    w.get_accessible().set_name(text or hint)
    if hint:
        w.set_tooltip_text(hint)
    w.connect("clicked",lambda _w:callback())
    return w


def heading(title,detail="",gap=6):
    b = box(label(title,"heading"),vertical=True,gap=gap)
    if detail:
        b.add(wrap(detail))
    b.set_valign(Gtk.Align.CENTER)
    return b


def card(title, detail, *actions, cls="", glyph=None):
    b = style(box(gap=16), "card",cls)
    if glyph:
        b.add(icon(glyph,25,True))
    expand(b,heading(title,detail))
    for w in actions:
        if w is not None:
            b.pack_start(w,False,False,0)
    return b


@lru_cache(maxsize=2)
def art(night):
    return GdkPixbuf.Pixbuf.new_from_file(str(payload.verified(
        "assets/horizon-night.png" if night else "assets/horizon-day.png")))


class Coast(Gtk.DrawingArea):
    """Scale the original ASTRAL scene once per allocation, with a readable left margin."""
    def __init__(self, night):
        super().__init__()
        self.night = night
        self.image = art(night)
        self.connect("draw",self.draw_coast)
        self.set_size_request(200,280)

    def draw_coast(self, _area, cr):
        w,h = self.get_allocated_width(),self.get_allocated_height()
        iw,ih = self.image.get_width(), self.image.get_height()
        ratio = max(w/iw,h/ih)
        cr.save()
        cr.translate((w-iw*ratio)*0.81,(h-ih*ratio)*0.52)
        cr.scale(ratio,ratio)
        Gdk.cairo_set_source_pixbuf(cr,self.image,0,0)
        cr.get_source().set_filter(cairo.FILTER_BILINEAR)
        cr.paint()
        cr.restore()
        shade = cairo.LinearGradient(0,0,w,0)
        rgb = (.074,.063,.146) if self.night else (.982,.961,.962)
        for t,alpha in ((0,.94),(.18,.86),(.30,.66),(.44,.23),(.58,0)):
            shade.add_color_stop_rgba(t,*rgb,alpha)
        cr.set_source(shade)
        cr.paint()
        return False

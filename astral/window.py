"""ASTRAL Linux desktop. I/O and engine tasks run outside the GTK event loop."""
from __future__ import annotations
from pathlib import Path
from datetime import datetime
from concurrent.futures import ThreadPoolExecutor
import os
import sys
import threading
import time

from . import VERSION, ENGINES, VODKA, PENGVIN, REVISION
from . import catalog, channel, core, discovery, engines, hardware, install, jobs, mods, payload, presence, saves, proton, preflight, stories
from .style import (Gtk, Gdk, GdkPixbuf, Pango, font, css, style, pad, box, expand, label,
                    wrap, icon, button, card, heading, Coast)
from gi.repository import GLib, Gio

PAGES = ("Home","Settings","Mods","Saves","Updates")
NAMES = {"default":"Automatic", "auto":"Display default", "title":"Game default", "proton":"Existing Proton", "managed":"ASTRAL setup",
         "wine":"Wine 64-bit", "off":"Off", "fsr":"FSR", "dlss":"DLSS", "xess":"XeSS",
         "fsr3":"FSR 3", "fsr4":"FSR 4", "first":"First uses", "smart":"Smart", "all":"All",
         "full":"Full", "fast":"Fast", "balanced":"Balanced", "quality":"Quality", "performance":"Performance"}


def shown(key):
    if key.isdigit():
        return key+" FPS"
    return NAMES.get(key, key.replace("x"," × "))


def story_origin(name):
    return "Started at the Prologue" if name=="New Prologue" else "Started from "+name


def startup_labels(choice):
    """A continued story is named after its origin, not its current save."""
    if choice.selected==stories.MAIN:
        return "Latest · Main saves",""
    if stories.PIN.fullmatch(choice.selected):
        return "Pinned · "+choice.label,"Each Play starts a new copy of this save."
    if stories.STORY.fullmatch(choice.selected):
        return "Continue · Latest in this story",story_origin(choice.label)+". Play resumes this story’s latest progress."
    return "Choose a new start","Open Saves to choose where Play starts."


def startup_error(message):
    dialog = Gtk.MessageDialog(message_type=Gtk.MessageType.WARNING, buttons=Gtk.ButtonsType.CLOSE,
                               text="ASTRAL couldn’t start")
    dialog.format_secondary_text(message)
    dialog.run()
    dialog.destroy()


class Window(Gtk.Window):
    def __init__(self, paths, fd, note=""):
        super().__init__(title="ASTRAL · Linux "+VERSION)
        self.set_default_size(1110,655)
        self.set_size_request(910,534)
        self.set_position(Gtk.WindowPosition.CENTER)
        self.paths, self.fd = paths, fd
        self.cfg = core.load(paths)
        self.discord = presence.Controller(paths)
        self.book = stories.Book(paths)
        self.vault = self.book.main
        self.vault.recover()
        self.save_offer = False
        self.review_open = False
        self.discovery_key = None
        self.machine = None
        self.page = "Home"
        self.busy = self.fetching = False
        self.task = self.candidate = self.pop = None
        self.statuses = {}
        self.mod_checks = {}
        self.mod_download = self.mod_tick = None
        self.closed = False
        self.provider = Gtk.CssProvider()
        self.widgets = {}
        self.nav = {}
        style(self,"astral")
        self._theme()
        Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(),self.provider,
                                                 Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION+30)
        self.set_icon_from_file(str(payload.verified("assets/horizon-star.svg")))
        self._header()
        self.base = box(vertical=True)
        self.add(self.base)
        self.banner = Gtk.Revealer()
        self.banner.set_transition_type(Gtk.RevealerTransitionType.SLIDE_DOWN)
        self.banner.set_transition_duration(120)
        self.base.add(self.banner)
        self.body = box(vertical=True)
        expand(self.base,self.body)
        self.connect("delete-event",self.close_request)
        self.connect("destroy",self._destroy)
        self.connect("key-press-event",self.keypress)
        self.show_page("Home")
        self.show_all()
        if note:
            self.message(note,error=True)
        self.refresh()
        GLib.idle_add(self.start_checks)

    @property
    def night(self):
        return self.cfg["theme"]=="night"

    @property
    def engine(self):
        return self.cfg["engine"]

    def _theme(self):
        Gtk.Settings.get_default().set_property("gtk-application-prefer-dark-theme",self.night)
        self.provider.load_from_data(css(self.night).encode())

    def _header(self):
        header = style(Gtk.HeaderBar(),"astral-top")
        header.set_show_close_button(True)
        header.set_decoration_layout(":minimize,maximize,close")
        self.set_titlebar(header)
        star = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(core.ROOT/"assets/horizon-star.svg"),40,40,True)
        brand = box(Gtk.Image.new_from_pixbuf(star),
                    box(label("ASTRAL","wordmark"),label(f"LINUX   /   {VERSION}","version"),vertical=True,gap=2),gap=12)
        brand.set_valign(Gtk.Align.CENTER)
        header.pack_start(brand)
        nav = box(gap=5)
        for page in PAGES:
            item = button(page,lambda p=page:self.show_settings(0) if p=="Settings" else self.show_page(p),"nav")
            self.nav[page] = item
            nav.add(item)
        header.set_custom_title(nav)
        self.theme_toggle = button("",self.switch_theme,"mode",hint="Change theme")
        self.set_theme_image()
        header.pack_end(self.theme_toggle)
        self.discord_button = button("", self.show_activity, "mode activity-button", hint="Discord activity")
        self.discord_button.get_child().destroy()
        self.discord_button.add(self._activity_image("discord.svg", 24))
        header.pack_end(self.discord_button)
        self._activity_hint()

    @staticmethod
    def _activity_image(name, size):
        path = payload.verified("assets/"+name)
        pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path), size, size, True)
        return Gtk.Image.new_from_pixbuf(pixbuf)

    def _activity_hint(self):
        hint = "Discord activity enabled" if self.discord.enabled else "Discord activity"
        self.discord_button.set_tooltip_text(hint)
        self.discord_button.get_accessible().set_name(hint)
        ctx = self.discord_button.get_style_context()
        if self.discord.enabled:
            ctx.add_class("sharing")
        else:
            ctx.remove_class("sharing")

    def show_activity(self):
        if self.pop:
            self.pop.popdown()
        popup = style(Gtk.Popover.new(self.discord_button), "astral activity-pop")
        self.pop = popup
        popup.set_position(Gtk.PositionType.BOTTOM)
        messages = {"off":"Activity sharing is off",
                    "ready":"Ready for your next game",
                    "waiting":"Waiting for Discord desktop",
                    "connected":"Discord confirmed the title and logo",
                    "partial":"Discord may show a different title or logo"}
        status = label(messages[self.discord.status()], "activity-status")
        preview = style(box(self._activity_image("gta_vi.png", 68),
                            box(label("PLAYING","activity-group"),label(presence.TITLE,"activity-title"),
                                status,vertical=True,gap=5),gap=15), "activity-preview")
        toggle = Gtk.Switch()
        toggle.set_valign(Gtk.Align.CENTER)
        toggle.get_accessible().set_name("Show gameplay on Discord")
        toggle.set_active(self.discord.enabled)
        detail = wrap("Shares the title, logo and elapsed time only while playing a game launched here. "
                      "Discord desktop must be open. Your activity privacy settings still apply.",width=44)
        problem = wrap("",width=44)
        problem.set_no_show_all(True)
        def update():
            if self.closed or self.pop is not popup or not popup.get_visible():
                return False
            text = messages[self.discord.status()]
            if status.get_text() != text:
                status.set_text(text)
            return True
        def changed(w, _):
            if self.discord.enabled == w.get_active():
                return
            try:
                self.discord.set_enabled(w.get_active())
                problem.hide()
            except (core.Problem, OSError):
                w.set_active(self.discord.enabled)
                problem.set_text("Couldn’t save. Check folder permissions. The previous setting may return after restarting.")
                problem.show()
            self._activity_hint()
            update()
        def dismissed(*_):
            if self.pop is popup:
                self.pop = None
            popup.destroy()
        toggle.connect("notify::active", changed)
        popup.connect("closed", dismissed)
        title = expand(box(self._activity_image("discord.svg",24),gap=10), label("Discord activity","heading"))
        title.add(button("",popup.popdown,"ghost","window-close","Close"))
        control = expand(box(gap=14),label("Show gameplay on Discord", "activity-toggle"))
        control.add(toggle)
        popup.add(pad(box(title,preview,control,detail,problem,vertical=True,gap=12),18,16))
        popup.show_all()
        popup.popup()
        GLib.timeout_add(1250,update)

    def set_theme_image(self):
        w = self.theme_toggle
        w.get_child().destroy()
        w.add(icon("weather-clear-night" if self.night else "weather-clear",21, True))
        hint = "Use day mode" if self.night else "Use night mode"
        w.set_tooltip_text(hint)
        w.get_accessible().set_name(hint)
        w.show_all()

    def switch_theme(self):
        if self.change("theme","day" if self.night else "night"):
            self._theme()
            self.set_theme_image()
            self.redraw()

    def close_request(self,*_):
        if self.busy:
            if getattr(self,"progress_label",None):
                self.progress_label.set_text("Close your game or finish the current operation before quitting.")
            return True
        return False

    def _destroy(self,*_):
        self.closed = True
        self.discord.stop()
        Gtk.StyleContext.remove_provider_for_screen(Gdk.Screen.get_default(),self.provider)
        if Gtk.main_level():
            Gtk.main_quit()

    def keypress(self,_,event):
        if event.keyval == Gdk.KEY_Escape:
            if self.pop:
                self.pop.popdown()
                self.pop = None
            elif self.banner.get_reveal_child() and not self.busy:
                self.dismiss()
            else:
                self.show_page("Home")
            return True
        if event.state & Gdk.ModifierType.CONTROL_MASK and Gdk.KEY_1 <= event.keyval <= Gdk.KEY_5:
            self.show_page(PAGES[event.keyval-Gdk.KEY_1])
            return True
        return False

    def change(self,key,value):
        try:
            cfg = core.checked({**self.cfg,key:value})
            core.save(self.paths,cfg)
            self.cfg = cfg
            return True
        except (core.Problem,OSError) as exc:
            self.message(str(exc),error=True)
            return False

    def show_page(self,page,offset=0.0):
        if self.pop:
            self.pop.popdown()
            self.pop=None
        self.page = page
        for name,w in self.nav.items():
            ctx = w.get_style_context()
            (ctx.add_class if name==page else ctx.remove_class)("active")
        self.widgets = {}
        self.scroll = None
        try:
            content = getattr(self,page.lower()+"_page")()
        except (core.Problem, OSError, ValueError) as e:
            content = pad(card("Unable to display "+page,str(e),
                               button("Retry",self.redraw),button("Local log",self.console)),32,25)
            content.set_valign(Gtk.Align.START)
        if page!="Home":
            viewport = style(Gtk.Viewport(),"viewport")
            viewport.set_shadow_type(Gtk.ShadowType.NONE)
            viewport.add(pad(content,38,28))
            self.scroll = scr = Gtk.ScrolledWindow()
            scr.set_policy(Gtk.PolicyType.NEVER,Gtk.PolicyType.AUTOMATIC)
            scr.add(viewport)
            content = scr
            if offset:
                def restore():
                    if self.scroll is scr:
                        scr.get_vadjustment().set_value(offset)
                    return False
                GLib.idle_add(restore)
        for old in self.body.get_children():
            old.destroy()
        expand(self.body,content)
        self.body.show_all()

    def redraw(self):
        if not self.closed:
            self.show_page(self.page,self.scroll.get_vadjustment().get_value() if self.scroll else 0)
        return False

    def message(self, text, error=False, action=None, title="", spinner=False):
        if self.closed:
            return False
        if self.banner.get_child():
            self.banner.get_child().destroy()
        b = style(box(gap=12),"alert","error" if error else "")
        if spinner:
            spin = Gtk.Spinner()
            spin.start()
            b.add(spin)
        else:
            b.add(icon("dialog-warning" if error else "dialog-information",18))
        expand(b,wrap(text,"",80))
        if action:
            b.add(button(title,action,"action"))
        if not spinner:
            b.add(button("",self.dismiss,"ghost","window-close","Dismiss"))
        self.banner.add(b)
        self.banner.show_all()
        self.banner.set_reveal_child(True)
        return False

    def dismiss(self):
        if not self.busy:
            self.banner.set_reveal_child(False)

    def confirm(self, title, details, action):
        dlg = Gtk.MessageDialog(transient_for=self, modal=True, destroy_with_parent=True,
                                message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.NONE,text=title)
        dlg.format_secondary_text(details)
        dlg.add_button("Cancel",Gtk.ResponseType.CANCEL)
        dlg.add_button(action,Gtk.ResponseType.OK)
        dlg.set_default_response(Gtk.ResponseType.CANCEL)
        result = dlg.run()
        dlg.destroy()
        return result == Gtk.ResponseType.OK

    def _background(self, work, done):
        def invoke():
            try:
                data = work()
                GLib.idle_add(finish,data,None)
            except Exception as exc:
                GLib.idle_add(finish,None,str(exc)[:680])
        def finish(value,error):
            if not self.closed:
                done(value,error)
            return False
        threading.Thread(target=invoke,daemon=True).start()

    def refresh(self):
        if getattr(self,"probing",False):
            return
        self.probing=True
        def done(value,error):
            self.probing=False
            if error:
                self.message(error,error=True)
                return
            self.machine=value
            if self.page in ("Settings","Home","Mods"):
                self.redraw()
            if not self.cfg["hint_seen"] and self.page=="Home":
                self.show_hint()
        self._background(hardware.probe,done)

    def show_hint(self):
        popup = Gtk.Popover.new(self.nav["Mods"])
        popup.set_modal(False)
        popup.set_position(Gtk.PositionType.BOTTOM)
        def close():
            popup.popdown()
            self.pop=None
        def go():
            close()
            self.show_page("Mods")
        row = box(button("Check out Mods → for our new trainer menu",go,"ghost"),
                  button("",close,"ghost","window-close","Dismiss"),gap=3)
        popup.add(pad(row,5,3))
        popup.show_all()
        popup.popup()
        self.pop=popup
        self.change("hint_seen",True)

    def choose_engine(self,key):
        if self.busy or self.engine==key:
            return
        if key=="pengvin" and (not self.machine or self.machine.reason(key)):
            self.message("PengVIn needs an AMD RDNA 2, 3 or 4 card on Linux.",True)
            return
        if self.change("engine",key):
            self.dismiss()
            self.redraw()


    def choices(self):
        row = box(gap=16)
        row.set_homogeneous(True)
        for key,name in ENGINES.items():
            picked = self.engine==key
            pg = key=="pengvin"
            reason = self.machine.reason(key) if self.machine else "Checking hardware…"
            locked = pg and bool(reason)
            subtitle = "Experimental  "+VODKA+"   ·   AMD & NVIDIA"
            if pg:
                subtitle = "Requires AMD RDNA 2, 3 or 4" if locked else "Native  "+PENGVIN+"   ·   "+self.machine.choose(key).label
            glyph = "changes-prevent" if locked else "object-select" if picked else "go-next"
            item = style(Gtk.Button(),"engine","selected" if picked and not locked else "")
            caption = label(subtitle,"note")
            caption.set_max_width_chars(41)
            caption.set_ellipsize(Pango.EllipsizeMode.END)
            inside = box(gap=10)
            expand(inside,box(label(name,"name"),caption,vertical=True,gap=3))
            inside.add(icon(glyph,21,picked and not locked))
            item.add(inside)
            item.set_tooltip_text(reason if locked else "Select "+name)
            item.set_sensitive(not self.busy and not locked)
            item.get_accessible().set_name(name+" · "+subtitle)
            item.connect("clicked",lambda _,k=key:self.choose_engine(k))
            expand(row,item)
            self.widgets[key]=item
        return row

    def home_page(self):
        root=box(vertical=True)
        hero=Gtk.Overlay()
        expand(root,hero)
        hero.add(Coast(self.night))
        data = box(vertical=True,gap=7)
        data.set_halign(Gtk.Align.START)
        data.set_valign(Gtk.Align.CENTER)
        data.set_margin_start(50)
        data.set_margin_top(12)
        data.set_margin_bottom(12)
        active=self.engine
        data.add(label("ACTIVE ENGINE","eyebrow"))
        badge=label(PENGVIN if active=="pengvin" else VODKA,"badge")
        badge.set_valign(Gtk.Align.CENTER)
        data.add(box(label(ENGINES[active],"hero-title"),badge,gap=18))
        action,detail=engines.next_step(self.paths,self.cfg,self.machine)
        if self.busy:
            action,detail="busy","A task is running"
        status=wrap(detail,"status",33)
        status.set_size_request(308,-1)
        dot=label("●","mark")
        dot.set_valign(Gtk.Align.START)
        data.add(box(dot,status,gap=10))
        playable=action=="play"
        title={"play":"Play","managed":"Set up VODKA","probe":"Check setup","busy":"In progress"}.get(action,"Set up" if not self.cfg["game"] else "Finish setup")
        start = self.setup_vodka if action=="managed" else lambda:self.run_engine("play") if playable else self.show_settings(0)
        main=button(title,start,
                    "action primary play","media-playback-start" if playable else "go-next",size=23)
        main.set_halign(Gtk.Align.START)
        main.set_sensitive(not self.busy)
        main.set_margin_top(17)
        data.add(main)
        self.widgets["main"]=main
        choice=self.book.choice()
        if choice.selected!=stories.MAIN:
            title,detail=startup_labels(choice)
            short=title[:38]+("…" if len(title)>38 else "")
            if stories.PIN.fullmatch(choice.selected):
                short+="  ·  New copy each Play"
            shortcut=button(short,lambda:self.show_page("Saves"),"story-hint",
                            "bookmark-new",hint=title+"\n"+detail+"\nOpen Saves",size=15)
            shortcut.get_accessible().set_name(title+". "+detail+" Open Saves")
            shortcut.set_halign(Gtk.Align.START)
            self.widgets["next-save"]=shortcut
            data.add(shortcut)
        elif not self.busy:
            key = (self.cfg["game"], self.cfg["prefix"], self.cfg["proton_prefix"])
            if key != self.discovery_key:
                self.discovery_key = key
                self.save_offer = False
                cfg = self.cfg.copy()
                def search():
                    if discovery.preview(self.vault.root, discovery.mounts())[0]:
                        return False
                    return bool(discovery.find(self.paths, cfg))
                def finished(offer, error):
                    if not error and offer and self.discovery_key == key and not self.busy:
                        self.save_offer = True
                        if self.page == "Home":
                            self.redraw()
                self._background(search, finished)
            if self.save_offer:
                def review():
                    self.review_open = True
                    self.show_page("Saves")
                shortcut = button("Existing saves found", review, "story-hint",
                                  "folder-open", hint="Review VODKA or LARP saves", size=15)
                shortcut.set_halign(Gtk.Align.START)
                self.widgets["save-offer"] = shortcut
                data.add(shortcut)
        hero.add_overlay(data)
        hero.set_overlay_pass_through(data,False)
        rail=style(box(vertical=True), "rail")
        rail.add(pad(self.choices(),32,15))
        root.add(rail)
        stats=box(gap=0)
        stats.set_homogeneous(True)
        for i,(glyph,name,value,target) in enumerate((
            ("video-display","Resolution",shown(self.cfg["resolution"]),"Settings"),
            ("preferences-system-time","Frame cap",shown(self.cfg["fps"]),"Settings"),
            ("view-grid","Upscaler",shown(self.cfg[active+"_scale"]),"Settings"),
            ("input-gaming","Trainer","Enabled" if self.cfg["trainer"] else "Disabled","Mods"))):
            b=style(Gtk.Button(),"stat")
            inside=box(icon(glyph,26,True),box(label(name,"stat-name"),label(value,"stat-value"),vertical=True,gap=3),gap=13)
            inside.set_halign(Gtk.Align.CENTER)
            b.add(inside)
            b.get_accessible().set_name(name+" · "+value)
            b.connect("clicked",lambda _,dest=target:self.show_settings(1) if dest=="Settings" else self.show_page(dest))
            cell=box()
            if i:
                cell.add(pad(style(Gtk.Separator(orientation=Gtk.Orientation.VERTICAL),"rule"),0,13))
            expand(cell,b)
            expand(stats,cell)
        root.add(style(box(pad(stats,5,7),vertical=True),"rail"))
        return root

    def page_title(self,title,info,action=None):
        row=box(gap=14)
        expand(row,box(label(title,"title"),wrap(info,"muted",72),vertical=True,gap=5))
        if action:
            row.add(action)
        row.set_margin_bottom(5)
        return row

    def group(self,txt):
        w = label(txt.upper(),"group")
        w.set_margin_top(13)
        return w

    def toggle(self,key,callback=None):
        w=Gtk.Switch(active=self.cfg[key],valign=Gtk.Align.CENTER)
        w.get_accessible().set_name(key.replace("_"," "))
        w.connect("notify::active",lambda a,_:(callback or (lambda val:self.change(key,val)))(a.get_active()))
        w.set_sensitive(not self.busy)
        self.widgets[key]=w
        return w

    def combo(self,key,redraw=False):
        c=Gtk.ComboBoxText()
        c.set_valign(Gtk.Align.CENTER)
        c.set_size_request(170,-1)
        for val in core.CHOICES[key]:
            c.append(val,shown(val))
        c.set_active_id(self.cfg[key])
        c.get_accessible().set_name(key.replace("_"," "))
        def choose(w):
            if w.get_active_id() and self.change(key,w.get_active_id()) and redraw:
                GLib.idle_add(self.redraw)
        c.connect("changed",choose)
        c.set_sensitive(not self.busy)
        self.widgets[key]=c
        return c

    def act(self,text,cb,glyph="",primary=False):
        w=button(text,cb,"action primary" if primary else "action",glyph)
        w.set_sensitive(not self.busy)
        return w

    def pick(self,title,folder=True):
        mode=Gtk.FileChooserAction.SELECT_FOLDER if folder else Gtk.FileChooserAction.OPEN
        dlg=Gtk.FileChooserNative.new(title,self,mode,"Choose","Cancel")
        dlg.set_local_only(True)
        choice=dlg.get_filename() if dlg.run()==Gtk.ResponseType.ACCEPT else None
        dlg.destroy()
        return Path(choice) if choice else None

    def locate(self,key,title,hint,folder=True):
        def setto(val):
            if self.change(key,str(val)):
                self.dismiss()
                self.redraw()
        def choose():
            selected=self.pick(title,folder)
            if selected:
                setto(selected)
        return card(title,self.cfg[key] or hint,
                    self.act("Reset",lambda:setto("")) if self.cfg[key] else None,
                    self.act("Browse",choose,"folder-open",key=="game" and not self.cfg[key]))


    def show_settings(self,section=0):
        self.section=section
        self.show_page("Settings")

    def settings_page(self):
        v=box(vertical=True,gap=12)
        v.add(self.page_title("Settings","Your display choices follow you between engines. Runtime setup stays separate.",
                              self.act("Local log",self.console,"utilities-terminal")))
        section=getattr(self,"section",0)
        row=box(gap=10)
        for ix,title in enumerate(("Setup","Picture","Shaders","System")):
            w=button(title,lambda i=ix:self.show_settings(i),"action primary" if section==ix else "action")
            self.widgets["sub"+str(ix)]=w
            row.add(w)
        v.add(row)
        if section==0:
            self.setup_cards(v)
        elif section==1:
            self.picture_cards(v)
        elif section==2:
            self.shader_cards(v)
        else:
            self.system_cards(v)
        return v

    def setup_cards(self,v):
        v.add(self.group("Game & engine"))
        v.add(self.choices())
        v.add(self.locate("game","Game folder","Put game_scarlett_master.exe beside the RPF files. You can also select the folder above game/."))
        mode,reason=engines.next_step(self.paths,self.cfg,self.machine)
        if self.cfg["game"] and mode not in ("play","managed"):
            v.add(wrap(reason,"accent",85))
        if self.cfg["game"]:
            try:
                note=preflight.game_notice(core.game_folder(self.cfg["game"],self.engine))
                if note:
                    v.add(wrap(note,"note",94))
            except (core.Problem,OSError):
                pass
        if self.engine=="vodka":
            self.vodka_cards(v)
        else:
            self.pengvin_cards(v)
        v.add(self.group("Before you play"))
        check=self.act("Check setup",lambda:self.run_engine("check"),"emblem-ok")
        play=self.act("Play",lambda:self.run_engine("play"),"media-playback-start",mode=="play")
        self.widgets.update(check_setup=check,play=play)
        v.add(card("Run a local check","Check game files, runtime and launch options. No game code runs or downloads start.",check,play))
        v.add(card("Automatic update checks","Check both engines and ASTRAL on startup. Every install requires your approval.",
                   self.toggle("auto_checks",self.auto_check)))
        v.add(card("Setup guide","Read the included Linux instructions offline.",
                   self.act("Read guide",self.guide,"help-browser")))

    def vodka_cards(self,v):
        v.add(self.group("VODKA   /   Experimental"))
        managed=self.cfg["runner"]=="managed"
        compiler=engines.compiler_ready(self.paths,self.cfg)
        steps=engines.managed_steps(self.paths,self.cfg)
        if steps:
            install_button=self.act("Set up VODKA",self.setup_vodka,"folder-download",True)
            self.widgets["setup_vodka"]=install_button
            v.add(card("Finish setup","Missing · "+engines.setup_names(steps)+
                       ". Review the downloads and test VODKA without loading your game.",install_button))
        v.add(card("Compatibility layer","Use ASTRAL’s tools or select your own Proton or Wine installation.",self.combo("runner",True)))
        if managed:
            installed=proton.ready(self.paths)
            v.add(card("GE-Proton 11-17 and umu 1.4.4",
                "Verified in your ASTRAL data folder." if installed else "571 MiB from GitHub. You can install just the runner first.",
                label("Installed","chip") if installed else self.act("Proton only",self.setup_proton,"folder-download")))
        elif self.cfg["runner"]=="proton":
            v.add(self.locate("proton","Proton folder","Find GE-Proton or Proton Experimental automatically. Install umu-launcher first."))
        else:
            v.add(self.locate("wine","Wine executable","Use wine from your PATH, or choose your 64-bit Wine binary.",False))
        if not managed:
            v.add(self.locate("prefix" if self.cfg["runner"]=="wine" else "proton_prefix","Wine prefix",
                "A dedicated prefix will be created for Proton." if self.cfg["runner"]=="proton" else
                "Choose a dedicated 64-bit Wine prefix with vkd3d-proton, DXVK and a Z: mapping."))
        v.add(card("Microsoft shader compiler",
                   "Verified for the selected runtime." if compiler else "Required for testing and playing. Uses curl and cabextract.",
                   label("Verified","chip") if compiler else
                   self.act("Set up compiler",lambda:self.run_engine("compiler"),"folder-download")))
        issue=engines.runner_problem(self.paths,self.cfg) or ("" if compiler else "Choose Set up compiler above first.")
        test=self.act("Test runtime",lambda:self.run_engine("runtime"),"system-run")
        self.widgets["runtime"]=test
        test.set_sensitive(not self.busy and not issue)
        v.add(card("Test the runtime", issue or
            "Start VODKA in configuration mode and verify save and cache paths. No game files are needed.",test))

    def pengvin_cards(self,v):
        v.add(self.group("PengVIn   /   Native AMD"))
        built=preflight.radv_ready(self.paths)
        local=preflight.use_local(self.paths)
        text=("Your existing build is selected. You can switch back without deleting it." if local else
              "Patched Mesa 26.3.1 is included for PengVIn. No build tools needed. Your system driver stays in place.")
        choose=None
        if built:
            choose=self.act("Use bundled" if local else "Use local build",lambda:self.select_driver(not local),"object-select")
            self.widgets["change_driver"]=choose
        v.add(card(preflight.driver_name(self.paths),text,choose or label("Included","chip")))
        advanced=Gtk.Expander(label="Advanced · Build a CPU-specific RADV driver")
        self.widgets["radv_advanced"]=advanced
        requirements=self.act("Requirements",self.radv_guide,"help-browser")
        build=self.act("Check build" if built else "Build locally",lambda:self.run_engine("mesa"),"system-run")
        self.widgets.update(build_requirements=requirements,build_driver=build)
        advanced.add(card("Optional build","Uses development packages and internet access. Skip this step for the bundled driver.",requirements,build))
        v.add(advanced)
        if self.machine and not self.machine.reason("pengvin") and self.machine.choose("pengvin").generation==4:
            v.add(card("Optional FSR 4","Request PengVIn’s FSR 4 runtime for your RDNA 4 device.",
                       self.act("Set up FSR 4",lambda:self.run_engine("fsr4"))))

    def select_driver(self,local):
        if self.busy:
            return
        try:
            preflight.choose_local(self.paths,local)
        except (OSError,core.Problem) as e:
            self.message(str(e),True)
            return
        self.redraw()
        self.message(preflight.driver_name(self.paths)+" selected. Use Check setup to verify your card.")

    def picture_cards(self,v):
        v.add(self.group("Shared picture settings"))
        v.add(card("Resolution","Set the game’s output size.",self.combo("resolution")))
        v.add(card("Frame cap","Select a target. Actual frame rate depends on your hardware and scene.",self.combo("fps")))
        v.add(card("Fullscreen","Use borderless fullscreen when supported.",self.toggle("fullscreen")))
        v.add(card("VSync","Request display synchronization.",self.toggle("vsync")))
        v.add(card("Performance overlay","Use the engine’s own overlay. PengVIn starts it at the top right.",self.toggle("hud")))
        v.add(self.group(ENGINES[self.engine]+"   /   Scaling"))
        key=self.engine+"_scale"
        v.add(card("Upscaler","Availability depends on the hardware and installed runtime libraries.",self.combo(key,True)))
        if self.cfg[key] not in ("default","title","off"):
            v.add(card("Render quality","Applies when supported by the selected upscaler.",self.combo("quality")))
            if self.engine=="vodka":
                v.add(self.locate("graphics","Optional graphics libraries","Choose your trusted x64 "+shown(self.cfg[key])+" runtime folder. The launcher does not include these libraries."))

    def shader_cards(self,v):
        count=len(core.cpus())
        limit=min(self.cfg["workers"] or count,count)
        v.add(self.group("Shader preparation"))
        top=style(box(vertical=True,gap=13),"card")
        name=label("", "chip")
        def caption(n):
            name.set_text(f"{n} of {count} logical CPUs" if n<count else f"All {count} logical CPUs")
        caption(limit)
        row=box(gap=12)
        expand(row,heading("CPU limit","Applies to the manual preparation below. Gameplay can still use every available CPU."))
        row.add(name)
        top.add(row)
        slider=Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL,1,max(2,count),1)
        slider.set_draw_value(False)
        slider.set_digits(0)
        slider.set_value(limit)
        slider.set_sensitive(count>1 and not self.busy)
        slider.get_accessible().set_name("Logical CPUs for manual shader preparation")
        def move(w):
            n=int(round(w.get_value()))
            caption(n)
            self.change("workers",n if n<count else 0)
        slider.connect("value-changed",move)
        self.widgets["workers"]=slider
        top.add(slider)
        v.add(top)
        if self.engine=="vodka":
            v.add(card("VODKA preparation","Fast covers less work up front. Full prepares the largest set.",self.combo("preparation")))
        else:
            v.add(card("PengVIn on launch","Smart lets the engine choose. Manual preparation below compiles all shaders except in First uses mode.",self.combo("precompile")))
        v.add(card("Prepare shaders","Each engine reuses its own compatible cache across launches and app updates.",
                   self.act("Prepare",lambda:self.run_engine("prepare"),"media-playback-start",True)))
        v.add(wrap("The first launch can still compile additional shaders. Switching engines does not mix Windows and native Vulkan caches.","note",93))

    def system_cards(self,v):
        v.add(self.group("Detected on this computer"))
        if self.machine:
            machine=self.machine
            v.add(card(machine.cpu,f"{machine.threads} available logical CPUs   ·   {machine.ram} GiB RAM   ·   "
                       +("x86-64-v3 detected" if machine.cpu_ok else "CPU requirements not met"),
                       self.act("Refresh",self.refresh,"view-refresh")))
            for g in machine.gpus:
                v.add(card(g.label,"Vulkan "+g.api+"   ·   PCI "+g.pci,glyph="video-display"))
            if machine.issue:
                v.add(wrap(machine.issue,"accent",80))
            for key,name in ENGINES.items():
                reason=machine.reason(key)
                v.add(card(name,reason or "Eligible graphics device. Game and driver compatibility still need a play test.",
                           label("Unavailable" if reason else "Eligible","chip")))
        else:
            v.add(card("Checking graphics devices","Detection uses vulkaninfo locally.",self.act("Refresh",self.refresh)))
        v.add(self.group("Launcher"))
        if install.managed_copy(self.paths):
            v.add(card("Application menu","Use the original launcher shortcut. It follows updates and rollbacks."))
        else:
            v.add(card("Application menu","Add this ASTRAL folder to the application menu for your Linux user only.",
                       self.act("Add shortcut",self.add_shortcut)))
        v.add(card("Local activity","Read recent setup and game output. Logs can include your file paths.",
                   self.act("View log",self.console),self.act("Open folder",lambda:self.open_dir(self.paths.state))))


    def mods_page(self):
        v=box(vertical=True,gap=12)
        v.add(self.page_title("Mods","Changes take effect on your next launch. Only add native code you trust.",
                              self.act("Trainer guide",self.trainer_guide,"help-browser")))
        enabled=self.cfg["trainer"]
        toggle=self.act("Disable" if enabled else "Enable",self.set_trainer,"",not enabled)
        self.widgets["trainer"]=toggle
        trainer=style(box(vertical=True,gap=12),"card highlight")
        row=box(gap=12)
        row.add(Gtk.Image.new_from_pixbuf(GdkPixbuf.Pixbuf.new_from_file_at_scale(
                str(core.ROOT/"assets/horizon-star.svg"),43,43,True)))
        expand(row,heading("ASTRAL Trainer","Story mode 1.0.2.1   ·   F4 or RB / R1 + D-pad Down"))
        row.add(label("Enabled" if enabled else "Disabled","chip"))
        row.add(toggle)
        trainer.add(row)
        trainer.add(wrap("One switch covers both engines. PengVIn uses a native preview with a smaller set of actions. "
                         "Save edits can persist after you disable the trainer.","muted",96))
        v.add(trainer)
        v.add(self.group("Downloads for "+ENGINES[self.engine]))
        v.add(self.choices())
        for item in catalog.available(self.engine):
            v.add(self.catalog_card(item))
        v.add(wrap("Auto updates only appear for ASTRAL supported mods. Check them in Updates.","muted",90))
        v.add(self.group("Mod library"))
        records=mods.entries(self.paths,self.engine)
        if enabled and any(r["enabled"] for r in records):
            v.add(wrap("The trainer needs its own session. Turn off other mods or disable the trainer to play.","accent",90))
        pg=self.engine=="pengvin"
        drop=Gtk.EventBox()
        frame=style(box(gap=13),"drop")
        frame.add(icon("folder-download",28,True))
        expand(frame,heading("Drop a "+("PengVIn package or .so" if pg else "VODKA .asi or .dll")+" here",
                             "Each import starts disabled. The original file stays in place."))
        if pg:
            frame.add(self.act("Folder",lambda:self.pick_mod(True)))
        frame.add(self.act("Choose file",lambda:self.pick_mod(False)))
        drop.add(frame)
        drop.drag_dest_set(Gtk.DestDefaults.ALL,[],Gdk.DragAction.COPY)
        drop.drag_dest_add_uri_targets()
        drop.connect("drag-data-received",self.drop_mod)
        drop.set_sensitive(not self.busy)
        v.add(drop)
        self.widgets["drop"]=drop
        for row in records:
            key=row["id"]
            on=row["enabled"]
            v.add(card(key,row["file"]+"   ·   "+("Enabled" if on else "Disabled"),
                       self.act("Disable" if on else "Enable",lambda k=key,b=on:self.toggle_mod(k,not b)),
                       self.act("Remove",lambda k=key:self.remove_mod(k))))
        if not records:
            v.add(wrap("No additional "+ENGINES[self.engine]+" mods have been imported.","note",80))
        return v

    def project(self, address):
        if address not in (catalog.HOMESTEAD, catalog.WEATHER, channel.VODKA_PAGE):
            return
        try:
            Gio.AppInfo.launch_default_for_uri(address, None)
        except GLib.Error as error:
            self.message(str(error), True)

    def with_meter(self, pair, row):
        if pair != self.mod_download:
            return row
        meter = Gtk.ProgressBar()
        meter.set_show_text(True)
        meter.set_text(str(self.mod_tick or "Connecting…"))
        meter.set_fraction(getattr(self.mod_tick, "fraction", 0.0))
        meter.get_accessible().set_name(catalog.offer(*pair).title+" download")
        self.widgets["mod-meter"] = meter
        return box(row, meter, vertical=True, gap=8)

    def catalog_card(self, item):
        engine, key = self.engine, item.key
        try:
            item = catalog.active(self.paths, engine, key)
            have = catalog.installed(self.paths, engine, key, display=True)
            on = catalog.selected(self.paths, engine, key)
        except (OSError, core.Problem):
            return card(item.title, "Cannot verify the installed version. Disable it before continuing.",
                        self.act("Disable",lambda:self.switch_mod(engine,key,False)))
        subtitle = ("Homes, garages and pets · H on foot in free roam." if key == "homestead"
                    else "Changes the weather every few in-game hours. PengVIn only.")
        if engine == "vodka":
            subtitle += " Experimental under Proton."
        actions = [self.act("Project ↗",lambda:self.project(item.page))]
        if not have:
            busy = self.mod_download == (engine,key)
            download = self.act("Downloading…" if busy else "Download",lambda:self.get_mod(engine,key),"folder-download",True)
            actions.append(download)
            self.widgets[key+"-download"] = download
        if have or on:
            toggle = self.act("Disable" if on else "Enable",lambda:self.switch_mod(engine,key,not on),"",not on)
            actions.append(toggle)
            self.widgets[key+"-toggle"] = toggle
        state = ("Enabled" if have else "Missing download") if on else ("Downloaded · Off" if have else "Off")
        row = card(item.title+"  "+item.version+"   ·   "+state,subtitle,*actions)
        return self.with_meter((engine,key), row)

    def get_mod(self, engine, key):
        if self.busy or engine != self.engine:
            return
        item = catalog.active(self.paths,engine,key)
        size = catalog.formatted_size(item.size)
        if self.confirm("Download "+item.title+" for "+ENGINES[engine]+"?",
                item.page+"\n\n"+size+" of third-party native code and assets. ASTRAL verifies the download "
                "against the pinned SHA-256. Downloading leaves your Enable setting unchanged.","Download"):
            self.perform("Downloading "+item.title+"…",lambda:catalog.download(self.paths,engine,key,self.progress),
                         package=(engine,key))

    def supported_updates(self, root):
        root.add(self.group("Mods"))
        root.add(wrap("Auto updates only appear for ASTRAL supported mods.","muted",90))
        count = 0
        for pair, base in catalog.OFFERS.items():
            engine, key = pair
            check = self.mod_checks.get(pair)
            have = catalog.installed(self.paths,engine,key,display=True)
            if not have and not (check and check.error):
                continue
            try:
                current = catalog.active(self.paths,engine,key)
            except (OSError, core.Problem):
                current = base
            if check and check.current != current:
                check = None
            pending = check and check.candidate and have
            actions = []
            title = f"{current.title}  ·  {ENGINES[engine]}"
            if self.fetching:
                detail = "Checking…"
            elif pending:
                item = check.candidate
                detail = f"{current.version}  →  {item.version}   ·   {catalog.formatted_size(item.size)}"
                name = "Downloading…" if self.mod_download == pair else "Download"
                action = self.act(name,lambda p=pair,c=check:self.update_mod(p,c),"folder-download",True)
                self.widgets["update-"+engine+"-"+key] = action
                actions.append(action)
            elif check and check.error:
                detail = check.error
            else:
                detail = current.version+"   ·   "+("Up to date" if check else "Use Check now to check for updates.")
            row = card(title,detail,*actions,cls="highlight" if pending and not self.fetching else "")
            root.add(self.with_meter(pair,row))
            count += 1
        if not count:
            root.add(card("No supported mods installed","Download a mod in Mods to check it here.",
                          self.act("Open Mods",lambda:self.show_page("Mods"))))

    def update_mod(self, pair, check):
        if self.busy or self.fetching or self.mod_checks.get(pair) != check or not check.candidate:
            return
        engine, key = pair
        item = check.candidate
        publisher = ("Homestead’s signed list on GTA HUB" if key == "homestead"
                     else "the published GitHub release digest")
        if self.confirm("Download "+item.title+" "+item.version+" for "+ENGINES[engine]+"?",
                f"Installed {check.current.version}   ·   {catalog.formatted_size(item.size)}\n{item.page}\n\n"
                f"ASTRAL will recheck {publisher} and the file hash. This native mod can change saves. "
                "Back up first. The previous archive stays on disk. Choose Enable in Mods to use this update."
                "\n\nSHA-256  "+item.sha, "Download"):
            self.perform("Checking "+item.title+"…",
                         lambda:catalog.update(self.paths,engine,key,check,self.progress),package=pair)

    def switch_mod(self, engine, key, on):
        if self.busy or engine != self.engine:
            return
        item = catalog.offer(engine, key)
        if on and not self.confirm("Enable "+item.title+" for "+ENGINES[engine]+"?",
                "This third-party mod runs native code on your next story launch. Only enable mods you trust. "
                "Back up your saves first. Changes can persist across slots. Disable to stop loading it.","Enable"):
            return
        self.perform("Checking "+item.title+"…",lambda:catalog.enable(self.paths,engine,key,on))

    def set_trainer(self):
        if self.cfg["trainer"]:
            if self.change("trainer",False):
                self.redraw()
                self.message("Trainer disabled for both engines on next launch.")
            return
        try:
            mods.policy(self.engine)
            core.require(not any(r["enabled"] for r in mods.entries(self.paths,self.engine)),
                         "Disable the other mods for this engine before enabling the trainer.")
        except core.Problem as exc:
            self.message(str(exc),True)
            return
        if not self.confirm("Enable the trainer for both engines?",
                "The trainer runs native code during single-player story sessions on the matching game version. "
                "This Linux preview has not been tested in live gameplay. Some PengVIn actions are unavailable. "
                "Use a separate save slot. ASTRAL checks the executable before loading the trainer and backs up existing progress.",
                "Enable"):
            return
        if self.change("trainer",True):
            self.redraw()
            self.message("Trainer enabled. ASTRAL will check the story executable before the next game starts.")

    def drop_mod(self,widget,context,x,y,selection,info,stamp):
        try:
            uris=selection.get_uris() or []
            core.require(len(uris)==1,"Drop one mod at a time.")
            path=Gio.File.new_for_uri(uris[0]).get_path()
            core.require(path,"Choose a local file or package folder.")
            self.import_mod(Path(path))
        except (core.Problem,GLib.Error,ValueError) as exc:
            self.message(str(exc),True)

    def pick_mod(self,folder):
        selected=self.pick("Choose a mod",folder)
        if selected:
            self.import_mod(selected)

    def import_mod(self,path):
        if self.busy:
            return
        key=self.engine
        self.perform("Importing mod…",lambda:mods.add(self.paths,key,path)+" imported and disabled.")

    def toggle_mod(self,key,on):
        if on and self.cfg["trainer"]:
            self.message("Disable the trainer first so another native mod cannot load beside it.",True)
            return
        if on and not self.confirm("Enable "+key+"?",
                "A native mod has the same file and network access as your Linux user. Enable only a trusted file. "
                "Its settings and compatibility are the mod author’s responsibility.","Enable"):
            return
        engine=self.engine
        def operation():
            mods.enable(self.paths,engine,key,on)
            return key+(" enabled." if on else " disabled.")
        self.perform("Checking mod files…",operation)

    def remove_mod(self,key):
        if self.confirm("Remove "+key+"?","ASTRAL moves its copy into removed-mods. Your original is untouched.","Remove"):
            try:
                mods.remove(self.paths,self.engine,key)
                self.redraw()
                self.message("Removed "+key+" from the active library.")
            except (core.Problem,OSError) as e:
                self.message(str(e),True)

    def saves_page(self):
        v=box(vertical=True,gap=11)
        v.add(self.page_title("Saves","Choose where Play starts in VODKA and PengVIn.",
                              box(self.act("Refresh",self.redraw,"view-refresh"),
                                  self.act("Import folder",self.import_saves,"folder-open"),gap=9)))
        holder=box(vertical=True,gap=11)
        self.widgets["save_view"]=holder
        v.add(holder)
        if self.busy:
            holder.add(wrap("Your save list will refresh when the current operation finishes.","muted",95))
            return v
        sources = box(vertical=True, gap=8)
        v.pack_start(sources, False, False, 0)
        v.reorder_child(sources, 1)
        sources.add(wrap("Looking for VODKA and LARP saves on local drives…", "muted", 85))
        cfg = self.cfg.copy()
        def show_sources(found, error):
            if self.widgets.get("save_view") is not holder or self.busy:
                return
            for child in sources.get_children():
                child.destroy()
            if error:
                sources.add(wrap("Could not finish searching. Use Import folder or Refresh.", "note", 88))
            elif not found:
                sources.add(wrap("No other VODKA or LARP saves in common locations. Use Import folder to choose one.", "muted", 90))
            else:
                expander = Gtk.Expander(label=f"VODKA & LARP saves  ·  {len(found)} found  ·  Review")
                options = box(vertical=True, gap=8)
                for i, source in enumerate(found):
                    count = "save" if source.count == 1 else "saves"
                    title = f"{source.label}   ·   {source.count} {count}   ·   {self.save_time(source.newest)}"
                    launch = self.act("Import saves", lambda s=source:self.import_saves(s), "folder-open")
                    self.widgets["import-source-"+str(i)] = launch
                    options.add(card(title, str(source.root), launch))
                expander.add(options)
                expander.set_expanded(self.review_open)
                def expanded(widget, _):
                    self.review_open = widget.get_expanded()
                expander.connect("notify::expanded", expanded)
                self.widgets["save-sources"] = expander
                sources.add(expander)
            sources.show_all()
        self._background(lambda:discovery.find(self.paths,cfg), show_sources)
        holder.add(wrap("Checking progress and recovery points…","muted",97))
        def load():
            try:
                info,issue=saves.inspect(self.vault.root,True),None
            except (OSError,core.Problem) as e:
                info,issue=None,str(e)
            try:
                rows,backup_issue=self.vault.history_list(),None
            except (OSError,core.Problem) as e:
                rows,backup_issue=[],str(e)
            try:
                catalog,problem=self.book.catalog(info),None
            except (OSError,core.Problem) as e:
                catalog,problem=None,str(e)
            return info,issue,rows,backup_issue,catalog,problem
        def done(data,error):
            if self.widgets.get("save_view") is not holder or self.busy:
                return
            for child in holder.get_children():
                child.destroy()
            if error:
                holder.add(wrap("Unable to check saves. "+error,"accent",80))
            else:
                self.render_saves(holder,*data)
            holder.show_all()
        self._background(load,done)
        return v

    @staticmethod
    def save_time(value):
        try:
            return datetime.fromtimestamp(value).strftime("%d %b %Y  ·  %H:%M")
        except (OSError,ValueError,OverflowError):
            return "Date unavailable"

    def choose_start(self,key,slot=None):
        if self.busy:
            return
        if key=="prologue" and not self.confirm("Start a new Prologue?",
                "Create a separate story for both engines. Future launches continue it. "
                "Choose Latest to return to your main saves.","Create story"):
            return
        if slot and not self.confirm("Pin this save?",
                slot.label+"\n"+slot.name+"  ·  "+self.save_time(slot.stamp)+"\n\n"
                "Every Play will start a new copy from this point. Choose Continue latest on a separate story "
                "to keep playing that copy. Your original will stay intact.","Pin save"):
            return
        def operation():
            choice=self.book.select(key,slot.source if slot else stories.MAIN)
            if key=="prologue":
                return "New Prologue · Separate story created. Play will continue its latest progress."
            return "Next launch · "+startup_labels(choice)[0]
        self.perform("Saving launch choice…",operation)

    def start_button(self,key,title,note,action,selected,locked=False,slot=None):
        b=style(Gtk.Button(),"story-slot","selected" if selected else "")
        top=box(gap=9)
        expand(top,label(note,"slot-name"))
        top.add(label(("✓  " if selected else "↗  ")+action,"slot-name"))
        name=label(title,"heading")
        name.set_ellipsize(Pango.EllipsizeMode.END)
        name.set_max_width_chars(28)
        inside=box(top,name,vertical=True,gap=5)
        if slot:
            inside.add(label(self.save_time(slot.stamp),"slot-info"))
        b.add(inside)
        b.set_sensitive(not self.busy and not locked)
        description=" · ".join([note,title]+([self.save_time(slot.stamp)] if slot else [])+[action])
        b.set_tooltip_text(description)
        b.get_accessible().set_name(description)
        b.connect("clicked",lambda _:self.choose_start(key,slot))
        self.widgets["start-"+key]=b
        return b

    def slot_grid(self,rows,library):
        grid=Gtk.Grid(column_homogeneous=True,column_spacing=11,row_spacing=10)
        for i,slot in enumerate(rows):
            chosen=slot.key==library.choice.selected and not library.issue
            note=slot.category+"  ·  "+slot.name+("  ·  Latest" if i==0 else "")
            grid.attach(self.start_button(slot.key,slot.title or slot.category,note,
                        "Pinned" if chosen else "Pin",chosen,library.used>=stories.MAX_STORIES,slot),
                        i%2,i//2,1,1)
        return grid

    def story_row(self,entry,library):
        story=entry.record
        current=story.key==library.choice.selected
        def open_story():
            try:
                self.book.story(story.key)
                self.open_dir(self.book.root/story.key)
            except (OSError,core.Problem) as e:
                self.message(str(e),True)
        use=self.act("✓  Continue latest" if current else "Continue latest",
                     lambda:self.choose_start(story.key),primary=current)
        self.widgets["start-"+story.key]=use
        name=label(story_origin(story.label),"heading")
        name.set_ellipsize(Pango.EllipsizeMode.END)
        name.set_max_width_chars(32)
        name.set_tooltip_text(story_origin(story.label)+". Continue latest resumes this story’s latest progress.")
        head=box(gap=12)
        expand(head,box(name,label("Created "+self.save_time(story.created),"note"),vertical=True,gap=5))
        head.add(self.act("Open folder",open_story,"folder-open"))
        head.add(use)
        row=style(box(head,vertical=True,gap=10),"card")
        if entry.issue:
            row.add(wrap(entry.issue,"accent",82))
        if entry.rows:
            row.add(self.slot_grid(entry.rows,library))
        elif not entry.issue:
            row.add(wrap("No saves yet. Continue to start the Prologue."))
        if entry.backups:
            drawer=Gtk.Expander(label="Story recovery  ·  "+str(len(entry.backups)))
            details=box(vertical=True,gap=7)
            for record in entry.backups:
                details.add(card(record["id"][:15]+" UTC",saves.count_label(record["slots"]),
                                 self.act("Restore copy",lambda r=record:self.restore_story(story,r))))
            drawer.add(details)
            row.add(drawer)
        return row

    def restore_story(self,story,record):
        if self.busy or not self.confirm("Restore this story?",
                story.label+"\n"+record["id"]+"\n\nOnly this playthrough changes. ASTRAL will keep the current "
                "progress before restoring. Other stories and main saves stay intact.","Restore story"):
            return
        def operation():
            self.book.restore(story.key,record["id"])
            return "Story restored. Choose Continue latest to play this copy."
        self.perform("Restoring a separate story…",operation)

    def render_saves(self,v,info,issue,rows,backup_issue,library,problem):
        if problem:
            v.add(wrap(problem,"accent",86))
            v.add(self.act("Use Latest",lambda:self.choose_start(stories.MAIN)))
        if library:
            latest=library.choice.selected==stories.MAIN
            full=library.used>=stories.MAX_STORIES
            title,detail=startup_labels(library.choice)
            summary=box(wrap(title,"heading",55),wrap(detail,"note",75) if detail else None,
                        vertical=True,gap=4)
            note=style(box(label("NEXT LAUNCH","group"),summary,gap=15),"story-note")
            v.add(note)
            if library.issue:
                v.add(wrap(library.issue,"accent",85))
            choices=box(gap=11)
            choices.set_homogeneous(True)
            expand(choices,self.start_button("latest","Latest","Main saves","Selected" if latest else "Use",latest))
            expand(choices,self.start_button("prologue","New Prologue","Start a separate story","Create",False,full))
            v.add(choices)
            if full:
                v.add(wrap("Open a story folder, close the game and launcher, then move the entire folder "
                           "outside the library to free a space. Keep a backup.","accent",88))
            v.add(self.group("Main saves"))
            if issue:
                v.add(wrap("Save check needs attention. "+issue,"accent",85))
            elif library.main:
                v.add(wrap("Pin a save to restart there every time you play. Each launch creates a new story.","note",92))
                v.add(self.slot_grid(library.main,library))
            else:
                v.add(wrap("No main story saves yet. Play normally or import a copy.","muted",85))
            v.add(self.group(f"Separate stories    {library.used} / {stories.MAX_STORIES}"))
            if library.used>len(library.stories):
                v.add(wrap("Some story folders need attention. The files have been kept.","accent",90))
            if not library.stories:
                v.add(wrap("Your Prologue and pinned playthroughs will appear here."))
            for entry in library.stories:
                v.add(self.story_row(entry,library))
        v.add(self.group("Main save tools"))
        detail="A clean exit alone doesn’t prove a save finished."
        if info:
            detail=saves.count_label(len(info.slots))+"  ·  "+saves.size_label(info.size)+"\n"+detail
        v.add(card("Shared progress",detail,self.act("Open folder",lambda:self.open_dir(self.paths.shared)),
                   self.act("Back up now",self.backup,"document-save")))
        v.add(self.group("Recovery points"))
        v.add(card("Recovery folder","First recovery copy plus up to eight newer backups, within 2 GiB. Identical copies are skipped.",
                   self.act("Open backups",lambda:self.open_dir(self.paths.backups))))
        if backup_issue:
            v.add(wrap("Recovery records need attention. "+backup_issue,"accent",85))
            return
        for record in rows:
            try:
                moment=datetime.strptime(record["id"][:15],"%Y%m%d-%H%M%S")
                stamp=moment.strftime("%d %b %Y   ·   %H:%M:%S UTC")
            except ValueError:
                stamp=record["id"]
            detail=f"{record['label']}   ·   {saves.count_label(record['slots'])}   ·   {saves.size_label(record['size'])}"
            v.add(card(stamp,detail,self.act("Restore",lambda r=record:self.restore(r))))
        if not rows:
            v.add(wrap("Your first recovery point is created when you back up or launch with existing saves."))

    def backup(self):
        def operation():
            result=self.vault.backup("Manual backup")
            return ("Recovery point verified · "+result["id"]) if result else "No progress to back up yet."
        self.perform("Checking shared saves…",operation)

    def import_saves(self, found=None):
        if self.busy:
            return
        source=found.root if found else self.pick("Select 7952987A, saves, or the data folder above it")
        if not source:
            return
        if self.confirm("Replace the shared save set?",
                str(source)+"\n\nASTRAL will validate the folder, back up your current progress and copy the selected saves. "
                "Choose Latest to use these main saves. Separate stories stay intact. Keep your original until you verify the slot in game.",
                "Back up & import"):
            self.save_offer = self.review_open = False
            self.discovery_key = None
            def operation():
                if found:
                    discovery.check(found)
                data=self.vault.import_from(source)
                return f"Imported and verified {saves.count_label(len(data.slots))}. Confirm your slot in game."
            self.perform("Validating and copying saves…",operation)

    def restore(self,record):
        if not self.confirm("Restore this recovery point?",
                record["label"]+"\n"+record["id"]+"\n\nThis replaces shared progress for both engines. ASTRAL will retain your current progress first. "
                "Damaged progress is moved to a separate recovery folder.","Restore"):
            return
        self.save_offer = False
        self.discovery_key = None
        def operation():
            data=self.vault.restore(record["id"])
            return f"Restored {saves.count_label(len(data.slots))}."
        self.perform("Restoring game progress…",operation)


    def updates_page(self):
        root=box(vertical=True,gap=12)
        check=self.act("Checking…" if self.fetching else "Check now",self.scan,"view-refresh",True)
        check.set_sensitive(not self.fetching and not self.busy)
        self.widgets["check"]=check
        root.add(self.page_title("Updates","Check public sources without an account. Nothing installs until you approve.",check))
        root.add(card("Check when ASTRAL opens","At most once every 12 hours. Checks ASTRAL, GitHub, GTA HUB and two public Radicle nodes.",
                      self.toggle("auto_checks",self.auto_check)))
        if self.candidate:
            root.add(self.group("Linux channel"))
            m=channel.decode(self.candidate)
            root.add(card("ASTRAL "+m["version"]+" is available","  ·  ".join(m["notes"]),
                          self.act("Review update",self.update_prompt,"folder-download",True),cls="highlight"))
        self.supported_updates(root)
        root.add(self.group("Installed builds"))
        entries=(("launcher","ASTRAL "+VERSION,"Linux preview · separate from the Windows feed"),
                 ("vodka","VODKA "+VODKA,"Experimental · GTA HUB"),
                 ("pengvin","PengVIn "+PENGVIN,"Linux native · Radicle main "+REVISION[:8]))
        for k,name,where in entries:
            result=self.statuses.get(k,"Checking…" if self.fetching else "Not checked")
            actions = [wrap(result,"note",36)]
            if k == "vodka":
                actions.append(self.act("Project ↗",lambda:self.project(channel.VODKA_PAGE)))
            root.add(card(name,where,*actions))
        root.add(wrap("When a verified Linux update is ready, one package updates the launcher, both engines and their trainer files together. "
                      "Upstream notices do not install development code. Your saves, mods and settings stay separate.","muted",102))
        ptr=install.pointers(self.paths)
        if ptr["current"]:
            root.add(card("Selected version "+ptr["current"],"Restart from the original application shortcut to use this selection.",
                          self.act("Previous version",self.rollback,"edit-undo")))
        return root

    def start_checks(self):
        if self.closed or not self.cfg["auto_checks"]:
            return False
        try:
            pending=self.paths.state/"pending.json"
            if pending.is_file():
                try:
                    notice=core.read_bytes(pending,32768)
                    planned=channel.decode(notice)
                    if channel.version(planned["version"])>channel.version(VERSION) and install.pointers(self.paths)["current"]!=planned["version"]:
                        self.candidate=notice
                        if not self.busy:
                            self.message("A verified Linux release is available.",action=self.update_prompt,title="Review update")
                    else:
                        pending.unlink()
                except (core.Problem,OSError):
                    pass
            stamp=(self.paths.state/"last-check").stat().st_mtime
            if 0 <= time.time()-stamp < 43200:
                self.mod_checks = catalog.pending(self.paths)
                if self.page == "Updates":
                    self.redraw()
                return False
        except OSError:
            pass
        self.scan(True)
        return False

    def auto_check(self,on):
        if self.change("auto_checks",on) and on:
            self.start_checks()

    def scan(self,automatic=False):
        if self.fetching:
            return
        self.fetching=True
        if self.page=="Updates":
            GLib.idle_add(self.redraw)
        def done(result,error):
            self.fetching=False
            if error:
                if not automatic:
                    self.message(error,True)
            else:
                (self.statuses,self.candidate),self.mod_checks=result
                try:
                    core.atomic(self.paths.state/"last-check",b"checked\n")
                    pending=self.paths.state/"pending.json"
                    if self.candidate:
                        core.atomic(pending,self.candidate)
                    elif self.statuses.get("launcher","").startswith("Up to date"):
                        pending.unlink(missing_ok=True)
                except OSError:
                    pass
                try:
                    catalog.remember(self.paths,self.mod_checks)
                except (OSError, core.Problem):
                    pass  # An unavailable notice cache must not suppress other channels.
                if self.candidate and not self.busy:
                    self.message("A verified Linux release is available.",action=self.update_prompt,title="Review update")
                elif not self.busy and any(m.candidate for m in self.mod_checks.values()):
                    self.message("Mod updates are available.",action=lambda:self.show_page("Updates"),title="Review mods")
            if self.page=="Updates":
                self.redraw()
        def sources():
            with ThreadPoolExecutor(2) as pool:
                builds = pool.submit(channel.scan)
                mod_results = catalog.scan(self.paths)
                return builds.result(), mod_results
        self._background(sources,done)

    def update_prompt(self):
        if not self.candidate or self.busy:
            return
        signed=self.candidate
        try:
            m=channel.decode(signed)
        except core.Problem as e:
            self.message(str(e),True)
            return
        description=(f"Linux {VERSION} → {m['version']}   ·   {m['size']/core.MIB:.1f} MiB\n"
                     f"VODKA {m['vodka']}   ·   PengVIn {m['pengvin']}\n\n"+"\n".join(m["notes"])+"\n\n"
                     "Download from the ASTRAL website, verify and stage for next start. GitHub is the backup. Your working copy and local data stay in place.")
        if not self.confirm("Install this Linux update?",description,"Download & stage"):
            return
        def operation():
            self.vault.backup("Before launcher update")
            v=install.stage(self.paths,signed,self.progress)
            self.candidate=None
            (self.paths.state/"pending.json").unlink(missing_ok=True)
            return "Verified "+v+". Close and reopen ASTRAL from the original folder."
        self.perform("Preparing the update…",operation)

    def rollback(self):
        if self.confirm("Return to the previous launcher?","Both engines will read your current shared saves. "
                        "A recovery point will be made first. Restart from your original launcher folder.","Select previous"):
            def operation():
                self.vault.backup("Before rollback")
                v=install.undo(self.paths)
                return "Restart from the original shortcut to use "+(v or "the original build")+"."
            self.perform("Verifying the previous selection…",operation)

    def open_dir(self,path):
        try:
            core.private(path)
            Gio.AppInfo.launch_default_for_uri(path.as_uri(),None)
        except (GLib.Error,OSError,core.Problem) as e:
            self.message(str(e),True)

    def add_shortcut(self):
        try:
            install.desktop(self.paths)
            self.message("ASTRAL added to your application menu. Keep this folder in place.")
        except (OSError,core.Problem) as e:
            self.message(str(e),True)

    def text_view(self,title,contents):
        dlg=Gtk.Dialog(title=title,transient_for=self,modal=True,destroy_with_parent=True)
        dlg.set_default_size(790,550)
        dlg.add_button("Close",Gtk.ResponseType.CLOSE)
        text=Gtk.TextView(editable=False,cursor_visible=False,monospace=True,wrap_mode=Gtk.WrapMode.WORD_CHAR)
        text.set_left_margin(20)
        text.set_right_margin(20)
        text.set_top_margin(16)
        text.set_bottom_margin(16)
        text.get_buffer().set_text(contents)
        sc=Gtk.ScrolledWindow()
        sc.add(text)
        expand(dlg.get_content_area(),sc)
        dlg.show_all()
        dlg.run()
        dlg.destroy()

    def guide(self):
        path=core.ROOT/"FIRST-STEPS.md"
        self.text_view("ASTRAL · First steps",core.read_bytes(path).decode() if path.is_file() else "Read FIRST-STEPS.md in the launcher folder.")

    def radv_guide(self):
        if self.busy:
            return
        def show(packages,error):
            if error:
                self.message(error,True)
                return
            if packages is None:
                status="Use your distribution’s equivalent build tools and development packages."
                command=preflight.UBUNTU
            elif packages:
                status=f"Optional packages missing · {len(packages)}"
                command="sudo apt install "+" ".join(packages)
            else:
                status="All listed Ubuntu build packages are installed."
                command=""
            self.text_view("PengVIn · Optional local build",
                "Use the bundled RADV driver to play without installing build tools. "
                "Building a separate CPU-specific driver requires internet access and at least 6 GiB free. "
                "The build runs inside your data folder. Your system graphics driver stays in place.\n\n"+
                status+("\n\nUbuntu 24.04 or Linux Mint 22 · For a local build only. Review this command before running it yourself.\n\n"+
                command if command else "")+"\n\nReturn to Advanced and choose Build locally to compile on this PC.")
        self._background(preflight.build_packages,show)

    def trainer_guide(self):
        try:
            path=payload.verified("payload/trainer/Trainer.md")
            self.text_view("ASTRAL · Trainer controls","Linux preview\n\nUse the Mods switch once for both engines. "
                "PengVIn runs a smaller native edition. Commands marked unavailable require Windows game services. "
                "The following guide covers the full VODKA edition.\n\n"+core.read_bytes(path).decode())
        except (core.Problem,OSError) as exc:
            self.message(str(exc),True)

    def console(self):
        try:
            self.text_view("ASTRAL · Local log",jobs.tail(self.paths) or "No completed tasks yet.")
        except (core.Problem,OSError) as exc:
            self.message(str(exc),True)

    def setup_vodka(self):
        if self.busy:
            return
        approved=engines.managed_steps(self.paths,self.cfg)
        if not approved:
            self.show_settings(0)
            return
        problem=engines.setup_problem(self.paths,self.cfg,approved)
        if problem:
            self.message(problem,True,self.guide,"Setup guide")
            return
        text=[]
        if "proton" in approved:
            text.append("GE-Proton 11-17 and umu 1.4.4 · 571 MiB from GitHub. Keep at least 5 GiB free.")
        if "compiler" in approved:
            text.append("Microsoft shader compiler · download the Windows SDK cabinet from Microsoft. Continue only if you can use it under its terms.")
        text.append("ASTRAL will verify these downloads and install them under your account. "
                    "The runtime test may download Steam Runtime and create a dedicated prefix. "
                    "It will not open the game or load mods.")
        if not self.confirm("Set up VODKA and test it?","\n\n".join(text),"Download & test"):
            return
        self.task=jobs.Task(self.paths,self.cfg,self.fd,self.progress)
        task=self.task
        self.perform("Preparing VODKA…",lambda:task.setup_vodka(approved),True)

    def setup_proton(self):
        if not self.busy and self.confirm("Set up Proton for VODKA?",
                "Download 571 MiB from the official GE-Proton and umu GitHub releases. "
                "ASTRAL will verify both downloads and install them under your user data folder. "
                "Keep at least 5 GiB free. The first game launch can also download Steam Runtime through umu.",
                "Download & set up"):
            self.perform("Preparing the local runner…",lambda:proton.setup(self.paths,self.progress))

    def run_engine(self,action):
        if self.busy:
            return
        if action in ("check","play","prepare","runtime") and self.engine=="vodka":
            steps=engines.managed_steps(self.paths,self.cfg)
            if steps:
                self.message("VODKA needs "+engines.setup_names(steps)+". Review setup to continue.",
                             action=self.setup_vodka,title="Set up VODKA")
                return
            if action != "runtime" and (engines.runner_problem(self.paths,self.cfg) or
                                        not engines.compiler_ready(self.paths,self.cfg)):
                message=engines.runner_problem(self.paths,self.cfg) or "Set up the Microsoft shader compiler first."
                self.message(message,True,lambda:self.show_settings(0),"Setup")
                return
        prompts={
            "compiler":("Set up the Microsoft compiler?","VODKA will download the Windows SDK cabinet from Microsoft, "
                        "verify the cabinet and DLL and install d3dcompiler_47.dll locally. Continue only if you can use the SDK under its terms.","Download"),
            "runtime":("Test your VODKA runtime?",
                       "ASTRAL will run VODKA in configuration mode without the game or any mods. "
                       "Proton may download the Steam Runtime and create a new prefix. Allow several minutes on the first run.",
                       "Run test"),
            "mesa":("Build a local AMD driver?","PengVIn will fetch pinned Mesa source, apply its own patch and compile in your ASTRAL data folder. "
                    "It may download Python build tools and use several gigabytes of storage. No system driver is replaced.","Start build"),
            "fsr4":("Download the optional FSR 4 runtime?","PengVIn will fetch files into the local dependency folder. Continue only if you can use this runtime.","Download"),
        }
        if action in prompts and not self.confirm(*prompts[action]):
            return
        labels={"play":"Starting "+ENGINES[self.engine]+"…","check":"Checking setup…","prepare":"Preparing shaders…",
                "runtime":"Testing VODKA without the game…","compiler":"Installing the compiler…","mesa":"Building local RADV…","fsr4":"Setting up FSR 4…"}
        if action=="play":
            self.save_offer = False
            self.discovery_key = None
            try:
                core.game_folder(self.cfg["game"],self.engine)
            except (core.Problem,OSError) as exc:
                self.message(str(exc),True,lambda:self.show_settings(0),"Settings")
                return
        self.task=jobs.Task(self.paths,self.cfg,self.fd,self.progress,presence=self.discord)
        task=self.task
        self.perform(labels[action],lambda:task.run(action),action=="prepare")

    def progress(self,text):
        def deliver():
            if self.busy and not self.closed and self.progress_label:
                self.progress_label.set_text(text[:126])
                if self.mod_download:
                    self.mod_tick = text
                    meter = self.widgets.get("mod-meter")
                    if meter:
                        meter.set_text(str(text))
                        meter.set_fraction(getattr(text, "fraction", 0.0))
            return False
        GLib.idle_add(deliver)

    def perform(self,title,work,cancel=False,package=None):
        if self.busy:
            return
        self.busy=True
        self.mod_download, self.mod_tick = package, None
        self.redraw()
        self.message(title,action=self.task.cancel.set if cancel else None,title="Cancel",spinner=True)
        self.progress_label=self.banner.get_child().get_children()[1]
        def done(value,error):
            self.busy=False
            self.progress_label=None
            if package and not error:
                self.mod_checks.pop(package, None)
            self.mod_download = self.mod_tick = None
            self.task=None
            self.redraw()
            if error:
                if error in (stories.MISSING,stories.FULL):
                    self.message(error,True,lambda:self.show_page("Saves"),"Saves")
                else:
                    self.message(error,True,self.console,"Local log")
            else:
                self.message(str(value))
        self._background(work,done)


def run(paths,fd,note=""):
    if Gdk.Screen.get_default() is None:
        raise core.Problem("Open ASTRAL in a graphical desktop session.")
    GLib.set_prgname("ASTRAL")
    GLib.set_application_name("ASTRAL")
    font()
    window=Window(paths,fd,note)
    Gtk.main()

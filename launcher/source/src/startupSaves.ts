import {invoke} from '@tauri-apps/api/core'
import {esc} from './ui'
import {t} from './i18n'
import {strokeIcon} from './horizon'
import './startupSaves.css'

export interface SaveSlot {
  id: string
  number: number
  auto: boolean
  modified: number
  story: string
  title: string
}
export interface Story {id:string; label:string; created:number}
export interface SaveLibrary {
  build: string
  shared: boolean
  selected: string
  selectedLabel: string
  unavailable: boolean
  slots: SaveSlot[]
  ignored?: number
  stories: Story[]
  capacity: number
  used: number
}
type Host = {blocked:()=>boolean; changed:(redraw:boolean)=>void; fail:(error:unknown)=>void}

const glyph = {
  clock: strokeIcon('<path d="M3 12a9 9 0 1 0 2-5.65L3 8.5m0-5v5h5"/><path d="M12 7v5l3 2"/>'),
  create: strokeIcon('<path d="M4 5a2 2 0 0 1 2-2h11a2 2 0 0 1 2 2v14H6a2 2 0 0 0-2 2zm0 16a2 2 0 0 0 2 2h13M11.5 7v8m-4-4h8"/>'),
  pin: strokeIcon('<path d="m16 3 5 5-2.5 1-4 5-.5 4-8-8 4-.5 5-4L16 3ZM3 21l7-7"/>'),
  check: strokeIcon('<path d="m5 12 4.5 4.5L19 7" stroke-width="2.5"/>'),
  next: strokeIcon('<path d="m9 5 7 7-7 7"/>'),
  story: strokeIcon('<path d="M5 3h14v18l-7-4-7 4zM9 7h6m-6 4h4"/>'),
  folder: strokeIcon('<path d="M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM3 10h18"/>'),
  sync: strokeIcon('<path d="M3 10a9 9 0 0 1 15-5l2 2m0-5v5h-5M21 14a9 9 0 0 1-15 5l-2-2m0 5v-5h5"/>'),
}
const clock = new Intl.DateTimeFormat(undefined,{dateStyle:'medium',timeStyle:'short'})

export function slotName(slot:SaveSlot):string {
  return slot.auto ? 'Autosave' : 'Manual '+String(slot.number+1).padStart(2,'0')
}
export function saveBlock(data:SaveLibrary):string {
  if(data.used>=data.capacity && data.selected.startsWith('slot-'))return 'No room for another playthrough. Choose Latest or continue an existing story.'
  if(data.unavailable)return 'Your selected save is unavailable. Choose another starting point.'
  return ''
}
/** A story's name records its origin. Its newest save can change after every Play. */
export function startupSummary(data:SaveLibrary) {
  if(saveBlock(data))return {short:'Choose a save',full:'Choose a save'}
  if(data.selected==='latest')return {short:'',full:'Latest'}
  if(data.selected.startsWith('slot-')) {
    const short='Pinned · '+data.selectedLabel
    return {short,full:short+' · Start a new copy on every Play'}
  }
  const story=data.stories.find(s=>s.id===data.selected)
  if(!story)return {short:'Choose a save',full:'Choose a save'}
  const created=new Date(story.created*1000)
  const when=story.created>0 && Number.isFinite(created.getTime())?' · Story created '+clock.format(created):''
  const items=data.slots.filter(s=>s.story===story.id)
  if(!items.length)return {short:'New Prologue',full:'New Prologue'+when}
  // The game resolves ties. Do not promise a particular slot when timestamps tie.
  const newest=items.reduce((a,b)=>a.modified>=b.modified?a:b)
  const known=newest.modified>0 && !items.some(s=>s!==newest && s.modified===newest.modified)
  const name=known ? newest.title.trim() || slotName(newest) : ''
  const short=name?'Continue · '+name:'Continue latest'
  return {short,full:(name?'Continue latest · '+name:'Continue latest')+when}
}

function timestamp(seconds:number):string {
  const date = new Date(seconds*1000)
  return seconds>0 && Number.isFinite(date.getTime())
    ? `<time datetime="${date.toISOString()}" title="${esc(date.toLocaleString())}">${esc(clock.format(date))}</time>`
    : 'Date unavailable'
}

function slots(data:SaveLibrary, story:string):string {
  const items = data.slots.filter(s=>s.story===story)
    .sort((a,b)=>b.modified-a.modified || a.number-b.number)
  if(!items.length)return `<p class="sv-empty">${story?'No saves yet. Continue this story to start from the Prologue.':'No main saves yet. Play normally or import an existing save folder.'}</p>`
  return `<div class="sv-slots">${items.map((slot,index)=>{
    const selected = data.selected===slot.id && !data.unavailable
    const label = slotName(slot)
    const file = 'SARC'+String(slot.number).padStart(4,'0')
    const title = slot.title?.trim()
    return `<button class="sv-slot" id="save-${esc(slot.id)}" type="button" data-action="select-startup-save"
      data-slot="${esc(slot.id)}" aria-pressed="${selected}" aria-haspopup="dialog"
      ${data.used>=data.capacity && !selected?'data-full disabled':''}>
      <span class="sv-slot-meta"><span>${esc(label)}</span> <span class="sv-file">${file}</span>
        ${!index && slot.modified>0?'<span class="sv-latest">Latest</span>':''}</span>
      <strong dir="auto" title="${esc(title || label)}">${esc(title || (slot.auto?'Automatic save':'Manual save'))}</strong>
      <span class="sv-slot-foot">${timestamp(slot.modified)}
        <span class="sv-pin">${selected?glyph.check+'Pinned':glyph.pin+'Pin'}</span></span>
    </button>`
  }).join('')}</div>`
}

function storyCard(data:SaveLibrary,story:Story):string {
  const selected = data.selected===story.id && !data.unavailable
  return `<section class="sv-story">
    <header><div>${glyph.story}<div><h3 dir="auto">${esc(story.label)}</h3><small>Created ${timestamp(story.created)}</small></div></div>
      <div><button type="button" class="btn sm" id="folder-${esc(story.id)}" data-action="open-story-folder" data-slot="${esc(story.id)}">${glyph.folder}Open folder</button>
      <button type="button" class="btn sm sv-continue" id="save-${esc(story.id)}" data-action="select-startup-save" data-slot="${esc(story.id)}"
         aria-pressed="${selected}">${selected?glyph.check+'Selected':'Continue latest'}</button></div>
    </header>${slots(data,story.id)}</section>`
}

export function renderSaveData(data:SaveLibrary):string {
  const ordinary = data.selected==='latest'
  const full = data.used>=data.capacity
  const issue = saveBlock(data)
  const activeStory = data.slots.find(s=>s.id===data.selected)?.story || data.selected
  const stories = [...data.stories].sort((a,b)=>Number(b.id===activeStory)-Number(a.id===activeStory) || b.created-a.created)
  return `<div class="sv-current" role="status">
      <span>Next launch</span><strong dir="auto">${esc(startupSummary(data).full)}</strong>
      <span class="sv-scope">${data.shared?'Shared across builds':esc(({fork:'ASTRAL',vodka:'VODKA',larp:'LARP'} as Record<string,string>)[data.build] || data.build)+' profile'}</span>
    </div>
    ${issue?`<p role="alert" class="sv-alert">${esc(issue)}</p>`:''}
    <div class="sv-choices">
      <button type="button" id="save-latest" data-action="select-startup-save" data-slot="latest" aria-pressed="${ordinary}">
        <span class="sv-graphic">${glyph.clock}</span>
        <span><strong>Latest</strong><small>Play normally with your main saves.</small></span>
        <span class="sv-sign">${ordinary?glyph.check:glyph.next}</span>
      </button>
      <button type="button" id="save-prologue" data-action="select-startup-save" data-slot="prologue" aria-haspopup="dialog"
        ${full?'data-full disabled':''}><span class="sv-graphic">${glyph.create}</span>
        <span><strong>New Prologue</strong><small>Start a separate story. Keep your saves.</small></span>
        <span class="sv-sign">${glyph.next}</span>
      </button>
    </div>
    ${full?`<p class="sv-alert">All ${data.capacity} story spaces are in use. To free space, open a story’s folder, close the game and launcher, then move that entire folder outside the library. Keep a backup.</p>`:''}
    ${data.ignored?`<p class="sv-alert">${data.ignored} ${data.ignored===1?'save belongs':'saves belong'} to a different player or game configuration. Only compatible saves appear here. Your files are unchanged.</p>`:''}
    <section class="sv-main">
      <h2>Main saves</h2>
      <p>Pin a save to restart from that point on every Play. Each launch creates a separate story.</p>
      ${slots(data,'')}
    </section>
    <section class="sv-stories">
      <div><h2>Separate stories</h2><span>${data.used} / ${data.capacity} used</span></div>
      ${stories.length?`<p>Choose Continue latest to keep progressing in a story, or pin one of its saves to start a new copy.</p>${stories.map(s=>storyCard(data,s)).join('')}`:
        '<p class="sv-empty">Your Prologue and pinned playthroughs will appear here.</p>'}
    </section>`
}

function confirmChoice(slot?:SaveSlot):Promise<boolean> {
  const dialog = document.createElement('dialog')
  dialog.className='save-confirm sv-confirm'
  dialog.setAttribute('aria-labelledby','sv-confirm-title')
  const name=slot ? (slot.title?.trim() || slotName(slot)) : ''
  dialog.innerHTML=`<form method="dialog"><h2 id="sv-confirm-title">${slot?'Pin this save?':'Start a new Prologue?'}</h2>
    ${slot?`<p><strong dir="auto">${esc(name)}</strong><br>${slotName(slot)} · ${timestamp(slot.modified)}</p>
      <p>Every time you press Play, ASTRAL will start a separate story from this save. Choose Continue latest in a story to keep playing that copy.</p>`:
      '<p>ASTRAL will create a separate story and select it for your next launch. Future launches will continue that story.</p>'}
    <p>Your main saves stay intact. Choose Latest to return to them.</p>
    <div><button class="btn sm" value="no" autofocus>Cancel</button>
    <button class="btn sm primary" value="yes">${slot?'Pin save':'Create story'}</button></div>
  </form>`
  document.body.append(dialog)
  return new Promise(resolve=>{
    dialog.addEventListener('close',()=>{dialog.remove();resolve(dialog.returnValue==='yes')},{once:true})
    dialog.showModal()
  })
}

// Native IPC temporarily disables the focused control. Restore only if the
// user is still on this page and hasn't moved focus to a different control.
function rememberFocus():()=>void {
  const active=document.activeElement
  const id=active?.closest('.sv-library') && active.id
  return ()=>{ if(id && document.activeElement===document.body)document.getElementById(id)?.focus({preventScroll:true}) }
}

export class StartupSaves {
  private host?:Host
  private data?:SaveLibrary
  private generation = 0
  private error = false
  private reading = false
  writing = false
  discovered = 0

  init(host:Host):void {
    this.host=host
    void this.refresh()
  }

  get offeringImport(): boolean {
    return this.discovered > 0 && !this.error && this.data?.selected === 'latest' &&
      !this.data.slots.length && !this.data.used
  }

  get blocked():string {
    if(this.writing)return 'Saving launch choice…'
    if(this.error)return 'Couldn’t read saves. Open Saves to retry.'
    return this.data ? saveBlock(this.data) : 'Checking saves…'
  }

  async refresh(reset=false):Promise<void> {
    if(!this.host || this.writing || (this.reading && !reset))return
    const restoreFocus = rememberFocus()
    const request = ++this.generation
    const previous = this.data
    const failed = this.error
    if(reset)this.data=undefined
    this.reading = true
    this.error = false
    this.host.changed(false)
    try {
      const data=await invoke<SaveLibrary>('save_library')
      if(request!==this.generation)return
      if(!data || !Array.isArray(data.slots) || !Array.isArray(data.stories))throw Error('Missing save library')
      this.data=data
    } catch {
      if(request!==this.generation)return
      this.error=true
      this.data=undefined
    } finally {
      if(request===this.generation) {
        this.reading=false
        this.host.changed(reset || failed!==this.error || JSON.stringify(previous)!==JSON.stringify(this.data))
        restoreFocus()
      }
    }
  }

  async choose(id:string):Promise<void> {
    const host=this.host, data=this.data
    if(!host || !data || this.reading || this.writing || host.blocked())return
    if(!data.unavailable && data.selected===id)return
    const slot=data.slots.find(s=>s.id===id)
    if(id!=='latest' && id!=='prologue' && !slot && !data.stories.some(s=>s.id===id))return
    if(id==='prologue' || slot) {
      if(data.used>=data.capacity || !await confirmChoice(slot))return
    }
    if(this.data!==data || this.reading || this.writing || host.blocked())return
    const restoreFocus = rememberFocus()
    this.writing=true
    host.changed(false)
    try {
      this.data=await invoke<SaveLibrary>('select_startup_save',{id})
    } catch(e) {
      // The native write may have succeeded before a later scan failed.
      // Never offer Play with a stale label or stale availability.
      this.writing=false
      await this.refresh(true)
      host.fail(e)
    } finally {
      this.writing=false
      host.changed(true)
      restoreFocus()
    }
  }

  async openFolder(id:string):Promise<void> {
    if(!this.host || this.host.blocked() || this.writing || !this.data?.stories.some(s=>s.id===id))return
    await invoke('open_story_folder',{id})
  }

  render(discovery = ''):string {
    return `<div class="sv-library">
      <div class="sv-tools">
        <button id="sv-refresh" type="button" class="btn sm" data-action="refresh-saves">${glyph.sync}Refresh</button>
        <button id="sv-manage" type="button" class="btn sm" data-action="open-saves">${glyph.folder}Import &amp; recovery</button>
      </div>
      <div id="sv-locked" class="sv-alert" role="status" hidden></div>
      ${discovery}
      ${this.error?'<p class="sv-alert" role="alert">Couldn’t read your saves. Close the game and choose Refresh to try again.</p>':
         this.data?renderSaveData(this.data):'<p class="sv-empty" role="status">Checking your saves…</p>'}
    </div>`
  }

  sync():void {
    const panel=document.querySelector<HTMLElement>('.sv-library')
    if(panel) {
      const locked=!!this.host?.blocked()
      panel.setAttribute('aria-busy',String(this.writing || this.reading))
      const note = document.getElementById('sv-locked')!
      note.hidden=!locked
      if(locked)note.textContent='Finish the current operation or close the game before changing saves.'
      for(const b of panel.querySelectorAll<HTMLButtonElement>('button')) {
        const disabled=locked || this.writing || this.reading || b.hasAttribute('data-full') || b.hasAttribute('data-scanning')
        if(b.disabled!==disabled)b.disabled=disabled
      }
    }
    const shortcut=document.getElementById('h-save-choice')
    if(shortcut) {
      const text=shortcut.querySelector('span')!
      const selected=this.data
      const issue=this.error || (selected && saveBlock(selected))
      const next=selected && startupSummary(selected)
      const offer=this.offeringImport
      const label=issue?'Choose a save':offer?t('Existing saves found'):next?.short ?? ''
      shortcut.hidden=!label
      if(text.textContent!==label)text.textContent=label
      shortcut.title=issue ? this.blocked : offer?t('VODKA & LARP saves'):next?.full ?? ''
    }
  }

  home():string {
    return `<button type="button" id="h-save-choice" data-tab="Saves" hidden>${glyph.story}<span></span>${glyph.next}</button>`
  }
}

/** Arrow keys and the standard D-pad move focus. Activation is always explicit. */
export function installSaveNavigation(available:()=>boolean):void {
  function overlay():HTMLDialogElement|null {
    return document.querySelector<HTMLDialogElement>('dialog[open]')
  }
  function active():boolean {
    if(!available() || document.hidden || !document.hasFocus())return false
    const modal=overlay()
    if(modal)return modal.classList.contains('sv-confirm')
    return !document.querySelector('.h-panel:not([hidden])')
  }
  function targets():HTMLButtonElement[] {
    const root = overlay() ?? document.querySelector('.sv-library')
    return [...(root?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)') ?? [])]
      .filter(button=>button.getClientRects().length)
  }
  function move(key:string):boolean {
    const actions=targets()
    if(!actions.length)return false
    const current=document.activeElement as HTMLButtonElement
    const i=actions.indexOf(current)
    let next=actions[i<0 ? 0 : i]
    if(key==='Home')next=actions[0]
    else if(key==='End')next=actions[actions.length-1]
    else if(i<0)next=actions.find(b=>b.getAttribute('aria-pressed')==='true') ?? next
    else {
      const b=current.getBoundingClientRect()
      const dir=key==='ArrowDown'||key==='ArrowRight'?1:-1
      const vertical=key==='ArrowDown'||key==='ArrowUp'
      let score=Infinity
      for(const button of actions) {
        if(button===current)continue
        const a=button.getBoundingClientRect()
        const x=(a.left+a.right-b.left-b.right)/2
        const y=(a.top+a.bottom-b.top-b.bottom)/2
        if((vertical?y:x)*dir<5)continue
        const distance=vertical?Math.abs(y)+Math.abs(x)*.24:Math.abs(x)+Math.abs(y)*6
        if(distance<score){next=button; score=distance}
      }
    }
    next.focus({preventScroll:true})
    next.scrollIntoView({block:'nearest',inline:'nearest'})
    return true
  }
  document.addEventListener('keydown', event=>{
    if(!active() || event.defaultPrevented || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey)return
    const target=event.target
    if(!(target instanceof Element) || !target.closest('.sv-library, .sv-confirm'))return
    if(['ArrowDown','ArrowUp','ArrowLeft','ArrowRight','Home','End'].includes(event.key) && move(event.key))event.preventDefault()
  })
  // A controller can navigate this tab and its confirmation only. It never
  // triggers a gameplay action, a system picker or an unrelated dialog.
  if(!navigator.getGamepads)return
  let timer:number|undefined
  let pressed:Set<number>|undefined
  function pause(){
    window.clearInterval(timer)
    timer=undefined
    pressed=undefined
  }
  function controller() {
    try { return Array.from(navigator.getGamepads()).find(g=>g?.connected && g.mapping==='standard') }
    catch { return undefined } // Gamepads may be disabled by the WebView.
  }
  function poll() {
    if(!active()){pause();return}
    const pad=controller()
    if(!pad){pause();return}
    const down=new Set([0,1,12,13,14,15].filter(i=>pad.buttons[i]?.pressed))
    const previous=pressed
    pressed=down
    if(!previous)return
    const key=[...down].find(i=>!previous.has(i))
    if(key===undefined)return
    if(key===0) {
      const current=document.activeElement as HTMLButtonElement
      if(targets().includes(current))current.click()
      else move('ArrowDown')
    } else if(key===1) {
      if(overlay())overlay()?.close('no')
      else document.getElementById('tab-Saves')?.focus()
    } else move(['ArrowUp','ArrowDown','ArrowLeft','ArrowRight'][key-12])
  }
  function check() {
    if(timer===undefined && active() && controller()) {
      timer=window.setInterval(poll,55)
      poll()
    }
  }
  window.addEventListener('gamepadconnected',check)
  window.addEventListener('focus',check)
  document.addEventListener('focusin',check)
  document.addEventListener('click',check)
}

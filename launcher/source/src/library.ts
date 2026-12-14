import {invoke} from '@tauri-apps/api/core'
import {listen} from '@tauri-apps/api/event'
import {esc} from './ui'
import {strokeIcon} from './horizon'
import './library.css'

const names={fork:'ASTRAL',vodka:'VODKA',larp:'LARP'}
type ID=keyof typeof names
type Item={id:ID;version:string;installed:boolean;active:boolean}
type Info={sourceError?:boolean;repo:string;shared:boolean;savePath:string;initialized:boolean}
type Release={id:ID;version:string;filename:string;newer:boolean;url:string;sha256:string;size:number}
type Transfer={id:ID;received:number;size:number}
type Action={kind:'download';release:Release}|{kind:'save';action:ID|'on'|'off'}
type Model={importSaves:()=>void;builds:Item[];blocked:()=>boolean;flush:()=>Promise<void>}
let model:Model
let info:Info
let dialog:HTMLDialogElement
let mode:'versions'|'saves'='versions'
const releases=new Map<ID,Release>()
const errors=new Map<ID,string>()
let working=false, scanning=false, draft='', status='', problem=false
let prompt:Action|null=null
let refreshOnClose=false, reviewed=false
const ids=Object.keys(names) as ID[]
const pretty=(n:number)=>(n/1048576).toFixed(1)+' MB'
const icon=strokeIcon('<path d="M12 3v12m-5-5 5 5 5-5M3 15v4a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-4"/>')
const close=strokeIcon('<path d="M5 5l14 14M5 19 19 5"/>')
export function libraryButton():string {
  return `<button type="button" id="h-library" data-action="open-library" aria-label="Updates and saves" title="Updates and saves">${icon}<i hidden></i></button>`
}
export function saveFolder(original:string):string{return info?.shared?info.savePath:original}
export function saveSummary():string{return info?.shared?'Graphics and saves are shared across builds.':'Graphics are shared. Each build has its own saves.'}
function updateNotice():void{
  const updates=[...releases.values()].filter(r=>r.newer && model.builds.some(b=>b.id===r.id && b.installed))
  const badge=document.querySelector<HTMLElement>('#h-library i')
  if (badge) {
    badge.hidden=updates.length===0
    badge.textContent=String(updates.length)
  }
  const toast=document.querySelector<HTMLElement>('#h-available')
  if (!toast) return
  toast.hidden=updates.length===0 || reviewed || dialog.open
  toast.textContent=updates.map(u=>names[u.id]+' '+u.version).join(' · ')+' available  →'
}
function row(id:ID):string{
  const b=model.builds.find(v=>v.id===id)!
  const r=releases.get(id)
  const offline=errors.get(id) || (id==='fork'&&info.sourceError?'Invalid source. Save a new one below.':'')
  const disconnected=id==='fork'&&!info.repo
  const state=info.sourceError&&id==='fork'?'Check failed':disconnected?'Connect GitHub below':offline?'Check failed':r?.newer?'Version '+r.version+' available':r?'Up to date':scanning?'Checking…':'Waiting to check'
  const source=id==='fork'?info.repo:id==='larp'?'larpcity/larp':'skuza-oss/vodka'
  return `<div class="lib-build">
    <i class="lib-mark ${id}" aria-hidden="true">${id==='fork'?'':names[id][0]}</i>
    <div class="lib-name"><strong>${names[id]}</strong>
      <small>${b.installed?'Installed '+esc(b.version):'Not installed'}${b.active?'  ·  Active':''}</small>
    </div>
    <div class="lib-state ${r?.newer?'new':offline?'err':''}">${esc(state)}
      <small>${esc(offline || source || 'Release feed not set')}</small></div>
    ${r?.newer?`<button type="button" class="btn sm primary" data-fetch="${id}" ${scanning||working?'disabled':''}>${b.installed?'Review':'Install'} · ${pretty(r.size)}</button>`:''}
    </div>`
}
function versions():string{
  return `<div class="lib-list">${ids.map(row).join('')}</div>
    <form id="lib-feed"><label for="lib-repo">ASTRAL on GitHub</label>
    <div><input id="lib-repo" spellcheck="false" autocomplete="off" placeholder="owner/repository" maxlength="180"
       value="${esc(draft)}" ${working?'disabled':''}>
      <button type="submit" class="btn sm" ${working||scanning?'disabled':''}>Save source</button></div>
    <small>Only connect a public repository you trust. Leave blank to disconnect.</small></form>`
}
function saves():string{
  return `<div class="lib-save">
      <div class="lib-line"><strong>Shared story saves</strong>
        <button type="button" class="lib-toggle" role="switch" aria-checked="${info.shared}" aria-label="Shared story saves" data-save="${info.shared?'off':'on'}"></button></div>
      <p>${info.shared?'All three builds use one save folder. ASTRAL backs it up before each session. The original profiles stay separate.':'Each build uses its own profile. Switching sharing back on resumes the shared copy.'}</p>
      <small>${info.shared?'Shared save location':'Active profile'}</small><code>${esc(info.savePath)}</code>
      <div class="lib-actions"><button type="button" class="btn sm primary" data-import>Import saves from a folder…</button></div>
    </div>
    ${info.shared?`<div class="lib-save"><strong>Start from an original profile</strong>
      <p>${info.initialized?'Replace the shared copy with a complete profile, including its autosave. ASTRAL backs up the current shared copy first.':'You can import your existing saves above. If you already have a VODKA profile in this installation, its manual saves take priority on first launch.'}</p>
      <div class="lib-actions">${ids.map(id=>`<button type="button" class="btn sm" data-save="${id}">Use ${names[id]} saves</button>`).join('')}</div>
      </div>`:''}`
}
function review(a:Action):string{
  if(a.kind==='download'){
    const r=a.release
    return `<h3>Install ${names[r.id]} ${esc(r.version)}?</h3>
      <p>Download ${esc(r.filename)} (${pretty(r.size)}) from GitHub and verify its SHA-256 before installing it in a new folder. The previous version stays on disk.</p>
      <p>${r.id==='fork'?'This release may also replace ASTRAL Launcher. Open it again after installation.':'Your ASTRAL launcher and saves stay in place.'} Local mods in the old build folder will stay there.</p>
      <code>${esc(r.url)}</code><code>SHA-256  ${esc(r.sha256)}</code>`
  }
  if(a.action==='on')return '<h3>Share saves across all builds?</h3><p>Use the shared copy for future sessions. Your original profiles will remain untouched. The first shared copy prioritizes VODKA manual saves.</p>'
  if(a.action==='off')return '<h3>Use separate profiles?</h3><p>Each game will save to its original profile. Your shared progress will remain available when you turn sharing on again.</p>'
  return `<h3>Use ${names[a.action]} saves?</h3><p>Replace all current shared slots with the original ${names[a.action]} profile, including its autosave. A backup will be kept. This changes the saves used by all three builds.</p>`
}

function paint():void{
  updateNotice()
  if(!dialog.open)return
  const old=dialog.querySelector<HTMLInputElement>('#lib-repo')
  const focused=old && old===document.activeElement
  const cursor=old?.selectionStart
  dialog.innerHTML=`<header><div><b>Updates & saves</b><small>ASTRAL Launcher 1.1.2</small></div>
    <button aria-label="Close" type="button" class="lib-x" data-dismiss ${working?'disabled':''}>${close}</button></header>
    <main>${prompt?`<section class="lib-review">${review(prompt)}<progress hidden></progress></section>`:`
      <div class="lib-tabs">
        <button type="button" data-mode="versions" aria-pressed="${mode==='versions'}">Build updates</button>
        <button type="button" data-mode="saves" aria-pressed="${mode==='saves'}">Saved games</button>
      </div>
      ${mode==='versions'?versions():saves()}`}
    </main><footer><span role="status" class="${problem?'err':''}">${esc(status || (mode==='versions'?'Checks at startup. Downloads require approval.':'Save changes apply on your next launch.'))}</span>
    ${prompt?`<button type="button" class="btn sm" data-back ${working?'disabled':''}>Cancel</button>
      <button type="button" class="btn sm primary" data-confirm ${working?'disabled':''}>${prompt.kind==='download'?'Download & install':'Confirm'}</button>`:
      mode==='versions'?`<button type="button" class="btn sm primary" data-scan ${scanning||working?'disabled':''}>${scanning?'Checking…':'Check now'}</button>`:
      `${info.shared&&!info.initialized?'<button class="btn sm primary" type="button" data-save="on">Prepare shared saves</button>':''}<button class="btn sm" type="button" data-dismiss>Done</button>`}
    </footer>`
  if(focused){
    const input=dialog.querySelector<HTMLInputElement>('#lib-repo')
    input?.focus()
    if(cursor!=null)input?.setSelectionRange(cursor,cursor)
  }
}

function report(text:string,err=false):void{
  status=text
  problem=err
  paint()
}
async function scan():Promise<void>{
  if(scanning||working)return
  scanning=true
  errors.clear()
  releases.clear()
  report('')
  await Promise.all(ids.map(async id=>{
    if(id==='fork'&&!info.repo)return
    try{releases.set(id,await invoke<Release>('scan_channel',{id}))}
    catch(e){errors.set(id,String(e))}
  }))
  scanning=false
  if(!prompt)report(errors.size?'Some checks failed. Local builds are still available.':'',!!errors.size)
  else updateNotice()
}

export function openLibrary(tab:'versions'|'saves'='versions'):void{
  if(tab==='versions')reviewed=true
  draft=info.repo
  mode=tab
  prompt=null
  if(!dialog.open)dialog.showModal()
  report('')
}

async function confirmAction(a:Action):Promise<void>{
  if(model.blocked())throw Error('Exit the game and finish other operations first.')
  working=true
  report(a.kind==='download'?'Verifying release…':'Backing up saves…')
  try{
    await model.flush()
    if(a.kind==='download'){
      const {id,version,sha256}=a.release
      const restart=await invoke<boolean>('install_channel',{id,version,sha256})
      model.builds.splice(0,model.builds.length,...await invoke<Item[]>('astral_builds'))
      releases.set(id,{...a.release,newer:false})
      refreshOnClose=true
      status=restart?'Installed. Close and reopen ASTRAL to finish.':'Installed. Close this panel to refresh Home.'
    }else{
      info=await invoke<Info>('manage_saves',{action:a.action})
      refreshOnClose=true
      status='Save selection updated. Close this panel to refresh Home.'
    }
    prompt=null
  }finally{working=false;paint()}
}

export async function prepareLibrary(options:Model):Promise<void>{
  model=options
  info=await invoke<Info>('library_info')
  dialog=document.createElement('dialog')
  dialog.id='lib-window'
  dialog.setAttribute('aria-label','Updates and saves')
  document.body.append(dialog)
  dialog.addEventListener('cancel',e=>{if(working)e.preventDefault()})
  dialog.addEventListener('close',()=>{if(refreshOnClose)window.location.reload();else updateNotice()})
  dialog.addEventListener('input',e=>{if(e.target instanceof HTMLInputElement)draft=e.target.value})
  dialog.addEventListener('submit',async e=>{
    e.preventDefault()
    if(working||scanning)return
    try{
      working=true
      info=await invoke<Info>('set_repository',{repo:draft.trim()})
      draft=info.repo
      working=false
      await scan()
    } catch(error){working=false;report(String(error),true)}
  })
  dialog.addEventListener('click',async e=>{
    const button=e.target instanceof Element?e.target.closest('button'):null
    if(!button||working||(button.type==='submit'&&button.form))return
    const d=button.dataset
    try{
      if('import' in d){dialog.close();model.importSaves();return}
      if('dismiss' in d){dialog.close();return}
      if('scan' in d){await scan();return}
      if(d.mode)mode=d.mode==='saves'?'saves':'versions'
      if('back' in d)prompt=null
      if(d.fetch){
        const release=releases.get(d.fetch as ID)
        if(release?.newer)prompt={kind:'download',release}
      }
      if(d.save)prompt={kind:'save',action:d.save as ID|'off'|'on'}
      if('confirm' in d&&prompt){await confirmAction(prompt);return}
      report('')
    }catch(error){report(String(error),true)}
  })
  await listen<Transfer>('channel-transfer',({payload:p})=>{
    if(!working||!dialog.open)return
    const meter=dialog.querySelector('progress')
    if(meter){meter.hidden=false;meter.max=p.size;meter.value=p.received}
    const label=dialog.querySelector('[role=status]')
    if(label)label.textContent=p.received===p.size?'Checking files…':pretty(p.received)+' of '+pretty(p.size)
  })
}
export function checkAtStartup():void{void scan()}


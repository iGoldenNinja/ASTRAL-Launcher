import {invoke} from '@tauri-apps/api/core'
import {listen} from '@tauri-apps/api/event'
import {esc} from './ui'
import {transferText, type ModTransfer} from './mods'
import {strokeIcon} from './horizon'
import './library.css'

const names={fork:'ASTRAL',vodka:'VODKA',larp:'LARP'}
type ID=keyof typeof names
type Item={id:ID;version:string;installed:boolean;active:boolean}
type LarpGpu='nvidia'|'amd'|'arc'
type LarpAdapter={gpu:LarpGpu;name:string}
const gpuLabels: Record<LarpGpu,string>={nvidia:'NVIDIA',amd:'AMD Radeon',arc:'Intel Arc'}
let selectedGpu:LarpGpu|null=null
function initialGpu(data:Info):LarpGpu|null{
  const vendors=new Set((data.larpAdapters??[]).map(a=>a.gpu))
  return vendors.size===1?[...vendors][0]:null
}
function gpuSelector():string{
  const entries=Object.entries(gpuLabels)
  const detected=info.larpAdapters??[]
  const active=info.larpInstalledGpu
  const caption=detected.length===0?'Choose the graphics card you use to play.':
    detected.map(a=>a.name).join(' · ')
  return `<div class="lib-gpus">
    <label for="lib-gpu">LARP download</label>
    <select id="lib-gpu" ${scanning||working?'disabled':''} aria-describedby="lib-adapter-info">
      <option value="" ${!selectedGpu?'selected':''} disabled>Choose graphics card</option>
      ${entries.map(([value,label])=>`<option value="${value}" ${selectedGpu===value?'selected':''}>${label}</option>`).join('')}
    </select>
    <small id="lib-adapter-info">${active?'Installed for '+gpuLabels[active]+'. ':''}${esc(caption)}</small>
  </div>`
}
function selectTarget(value:string):void{
  if(scanning||working||prompt||!Object.prototype.hasOwnProperty.call(gpuLabels,value))return
  selectedGpu=value as LarpGpu
  releases.delete('larp')
  errors.delete('larp')
  report('Select Check now to look for the '+gpuLabels[selectedGpu]+' download.')
  dialog.querySelector<HTMLSelectElement>('#lib-gpu')?.focus()
}
type Info={privatePreview?:boolean;larpAdapters:LarpAdapter[];larpInstalledGpu:LarpGpu|null;larpInstallIssue?:string|null;startupChecks:boolean;startupDue:boolean;pending:Release[];pendingMod?:ModUpdate|null;shared:boolean;savePath:string;initialized:boolean}
type Session={folder:string;id:ID;stamp:number;bytes:number}
type BackupInventory={
  path:string;limit:number;byteLimit:number;sessions:Session[]
  automaticBytes:number;totalBytes:number;incomplete:boolean
}
type Release={larpGpu?:LarpGpu|null;gpuSwitch?:boolean;id:ID;version:string;filename:string;newer:boolean;url:string;sha256:string;size:number}
type Transfer={id:ID;received:number;size:number}
type ModUpdate={installed:string;version:string;size:number;sha256:string;newer:boolean}
type Action={kind:'mod';release:ModUpdate}|{kind:'download';release:Release}|{kind:'save';action:ID|'on'|'off'}
type Model={refreshMods:()=>Promise<void>;importSaves:()=>void;refresh?:()=>Promise<void>;builds:Item[];blocked:()=>boolean;flush:()=>Promise<void>}
let model:Model
let info:Info
let dialog:HTMLDialogElement
let backups:BackupInventory|string|null=null
let backupRequest=0
let mode:'versions'|'saves'='versions'
let modOffer:ModUpdate|null|undefined
let modError=''
let installedModVersion=''
const releases=new Map<ID,Release>()
const errors=new Map<ID,string>()
let working=false, scanning=false, status='', problem=false
let prompt:Action|null=null
let refreshOnClose=false, reviewed=false, startupChecked=false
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
  const updates=ids.map(id=>releases.get(id)).filter((r):r is Release=>!!r).filter(r=>r.newer && (r.id==='fork' || model.builds.some(b=>b.id===r.id && b.installed)))
  const labels=updates.map(u=>(u.id==='fork'?'ASTRAL Launcher':names[u.id])+' '+u.version)
  if(modOffer?.newer)labels.push('Homestead '+modOffer.version)
  const badge=document.querySelector<HTMLElement>('#h-library i')
  if (badge) {
    badge.hidden=labels.length===0
    badge.textContent=String(labels.length)
  }
  const toast=document.querySelector<HTMLElement>('#h-available')
  if (!toast) return
  toast.hidden=labels.length===0 || reviewed || dialog.open
  toast.textContent=labels.join(' · ')+' available  →'
}
function row(id:ID):string{
  const b=model.builds.find(v=>v.id===id)!
  const r=releases.get(id)
  const offline=(id==='larp'?info.larpInstallIssue:null)||errors.get(id)
  const missingEngine=id==='fork' && !b.installed && !r?.newer
  const offered=r?.newer||r?.gpuSwitch
  const state=id==='fork'&&info.privatePreview?'Private test build':id==='larp'&&info.larpInstallIssue?'Check LARP installation':id==='larp'&&!selectedGpu?'Choose graphics card':r?.gpuSwitch&&r.larpGpu?'Switch to '+gpuLabels[r.larpGpu]:missingEngine?'Engine missing':offline?'Check unavailable':r?.newer?'Version '+r.version+' available':r?'Up to date':scanning?'Checking…':'Not checked'
  const archive=r?.id==='larp' && r.url.startsWith('https://git.gtahub.st/')
  const source=id==='fork'&&info.privatePreview?'Public updates off':missingEngine?'Extract the complete ASTRAL ZIP into a new folder.':id==='fork'?'Official website + GitHub':id==='larp'?archive?'LARP City unavailable · verified archive on GTA HUB':'LARP City':'GTA HUB · VODKA'
  return `<div class="lib-build">
    <i class="lib-mark ${id}" aria-hidden="true">${id==='fork'?'':names[id][0]}</i>
    <div class="lib-name"><strong>${names[id]}</strong>${id==='fork'?'':` <button type="button" class="lib-project" data-project="${id}" aria-label="Open ${names[id]} project">Project ↗</button>`}
      <small>${b.installed?'Installed '+esc(b.version):'Not installed'}${b.active?'  ·  Active':''}</small>
    </div>
    <div class="lib-state ${offered?'new':offline?'err':''}">${esc(state)}
      <small>${esc(offline || source)}</small></div>
    ${r&&offered?`<button type="button" class="btn sm primary" data-fetch="${id}" ${scanning||working?'disabled':''}>${b.installed?'Review':'Install'} · ${pretty(r.size)}</button>`:''}
    </div>`
}
export function syncHomestead(installed: boolean, version?: string): void {
  const next = installed ? version || '0.3.0' : ''
  if (installedModVersion === next) return
  installedModVersion = next
  if (modOffer?.installed !== next) {
    modOffer = undefined
    modError = ''
  }
  if (dialog?.open && mode === 'versions' && !working && !prompt) paint()
  else if (dialog) updateNotice()
}

function modUpdates():string{
  const r=modOffer
  const current=r?.installed || installedModVersion
  const state=modError || (scanning ? 'Checking…' : r?.newer ? 'Version '+r.version+' available'
    : r ? 'Up to date' : r === null && !current ? 'Install Homestead from Mods to check for updates.'
    : 'Use Check now to check installed mods.')
  const row=current?`<div class="lib-build">
    <i class="lib-mark fork" aria-hidden="true"></i>
    <div class="lib-name"><strong>Homestead</strong><small>Installed ${esc(current)}</small></div>
    <div class="lib-state ${r?.newer?'new':modError?'err':''}">${esc(state)}<small>${r?'Signed by the publisher':'GTA HUB · seven'}</small></div>
    ${r?.newer?`<button type="button" class="btn sm primary" data-update-mod="homestead" ${working||scanning?'disabled':''}>Download · ${(r.size/1048576).toFixed(1)} MiB</button>`:''}
  </div>`:`<p class="${modError?'err':''}">${esc(state)}</p>`
  return `<section id="lib-mods" aria-labelledby="lib-mods-title"><strong id="lib-mods-title">Mods</strong>
    <small>Auto updates only appear for ASTRAL supported mods.</small>${row}</section>`
}
function versions():string{
  return `<div class="lib-list">${ids.map(row).join('')}${gpuSelector()}</div>
    ${modUpdates()}
    <section id="lib-feed">
      <div class="lib-line"><strong id="lib-start-label">Check for updates at startup</strong>
        <button type="button" class="lib-toggle" role="switch" aria-labelledby="lib-start-label" aria-checked="${info.startupChecks}" data-startup ${working?'disabled':''}></button></div>
      <small>${info.privatePreview?'Private ASTRAL stays on this build.':'ASTRAL checks its website and GitHub, then downloads from Cloudflare R2 with GitHub as a backup.'} VODKA and installed Homestead packages check GTA HUB. LARP checks LARP City. Downloads need your approval.</small>
      <div class="lib-line"><strong>Earlier versions</strong>
        <button type="button" class="btn sm" data-history>Release history ↗</button></div>
      <small>For a manual rollback, back up your saves first. Download and check the chosen ZIP, then extract it in a separate empty folder. Startup checks never install an update automatically.</small>
    </section>`
}
async function loadBackups():Promise<void>{
  const request=++backupRequest
  backups=null
  let result:BackupInventory|string
  try{result=await invoke<BackupInventory>('session_backups')}
  catch(error){result=String(error)}
  if(request!==backupRequest)return
  backups=result
  const panel=dialog.querySelector('#lib-backups')
  if(panel)panel.innerHTML=backupList(backups)
}

function backupList(data:BackupInventory|string|null):string{
  if(data===null)return '<small>Reading automatic backups…</small>'
  if(typeof data==='string')return `<small class="err">Could not list automatic backups. ${esc(data)}</small>`
  const {path,limit,byteLimit,sessions,automaticBytes,totalBytes,incomplete}=data
  const size=(n:number)=>n>=2**30?(n/2**30).toFixed(2)+' GiB':
    n>=104858?(n/2**20).toFixed(1)+' MiB':Math.ceil(n/1024)+' KiB'
  const measured=(n:number)=>(incomplete?'At least ':'')+size(n)
  return `<div class="lib-line"><strong>All save backups</strong><b>${measured(totalBytes)}</b></div>
    ${incomplete?'<small class="err">Partial totals. Some files could not be read or were linked and skipped.</small>':''}
    <details>
    <summary><strong>Automatic backups</strong> · ${sessions.length} of ${limit} · ${measured(automaticBytes)} of ${size(byteLimit)}</summary>
    <p>ASTRAL keeps up to ${limit} shared sessions across all builds. Older automatic copies rotate only after a new copy is verified. If the two newest copies cannot fit, Play stops to protect your progress.</p>
    <small>The total measures file sizes in the backup folder and local saves-backup-* folders. Initial copies, imports, older formats, manual copies and cleanup leftovers stay outside the automatic limit.</small>
    <p>Keep room for a full copy. To free space, close the game, verify an independent copy and move older backups outside the launcher folder. Keep your initial backups. Review any .astral-retired-* folders for leftover files.</p>
    <small>Backup folder</small><code>${esc(path)}</code>
    ${sessions.length?`<p>To restore a copy containing story saves, choose Import saves from a folder and select its path below.</p>
      <ol>${sessions.map(entry=>`<li><div class="lib-line"><b>${names[entry.id]} · ${esc(new Date(entry.stamp).toLocaleString())}</b><span>${size(entry.bytes)}</span></div>
        <code>${esc(path)}\\${esc(entry.folder)}</code></li>`).join('')}</ol>`:
        '<p>No automatic backups yet. The first copy is made before you play with nonempty shared saves.</p>'}
  </details>`
}

function saves():string{
  return `<div class="lib-save">
      <div class="lib-line"><strong>Shared story saves</strong>
        <button type="button" class="lib-toggle" role="switch" aria-checked="${info.shared}" aria-label="Shared story saves" data-save="${info.shared?'off':'on'}"></button></div>
      <p>${info.shared?'All three builds use one save folder. ASTRAL backs it up before each session. The original profiles stay separate.':'Each build uses its own profile. Switching sharing back on resumes the shared copy.'}</p>
      <small>${info.shared?'Shared save location':'Active profile'}</small><code>${esc(info.savePath)}</code>
      <div class="lib-actions"><button type="button" class="btn sm primary" data-import>Import saves from a folder…</button></div>
    </div>
    <div class="lib-save" id="lib-backups" aria-live="polite">${backupList(backups)}</div>
    ${info.shared?`<div class="lib-save"><strong>Start from an original profile</strong>
      <p>${info.initialized?'Replace the shared copy with a complete profile, including its autosave. ASTRAL backs up the current shared copy first.':'You can import your existing saves above. If you already have a VODKA profile in this installation, its manual saves take priority on first launch.'}</p>
      <div class="lib-actions">${ids.map(id=>`<button type="button" class="btn sm" data-save="${id}">Use ${names[id]} saves</button>`).join('')}</div>
      </div>`:''}`
}
function review(a:Action):string{
  if(a.kind==='mod'){
    const r=a.release
    return `<h3>Download Homestead ${esc(r.version)}?</h3>
      <p>Installed ${esc(r.installed)} · ${(r.size/1048576).toFixed(1)} MiB from seven on GTA HUB.</p>
      <p>Back up your saves first. This native mod runs with your permissions. ASTRAL will recheck the publisher’s signature and file hash. The new version stays off until you enable it in Mods.</p>
      <code>SHA-256  ${esc(r.sha256)}</code>`
  }
  if(a.kind==='download'){
    const r=a.release
    return `<h3>Install ${r.id==='fork'?'ASTRAL Launcher':names[r.id]} ${esc(r.version)}${r.larpGpu?' · '+gpuLabels[r.larpGpu]:''}?</h3>
      ${r.gpuSwitch?'<p>This switches the LARP graphics package without changing the version. It does not change Windows graphics settings.</p>':''}
      <p>Download ${esc(r.filename)} (${pretty(r.size)}) from ${r.id==='fork'?'the ASTRAL website (GitHub backup)':r.id==='vodka'?'GTA HUB':r.url.startsWith('https://git.gtahub.st/')?'the verified GTA HUB archive (LARP City is unavailable, so newer releases may exist)':'LARP City'} and verify its SHA-256 before installing it in a new folder. The previous version stays on disk.</p>
      <p>${r.id==='fork'?'This updates ASTRAL Launcher and its game engine. Close and reopen ASTRAL to use the new version.':'Your ASTRAL launcher and saves stay in place.'} Local mods in the old build folder will stay there.</p>
      <code>${esc(r.url)}</code><code>SHA-256  ${esc(r.sha256)}</code>`
  }
  if(a.action==='on')return '<h3>Share saves across all builds?</h3><p>Use the shared copy for future sessions. Your original profiles will remain untouched. The first shared copy prioritizes VODKA manual saves.</p>'
  if(a.action==='off')return '<h3>Use separate profiles?</h3><p>Each game will save to its original profile. Your shared progress will remain available when you turn sharing on again.</p>'
  return `<h3>Use ${names[a.action]} saves?</h3><p>Replace all current shared slots with the original ${names[a.action]} profile, including its autosave. A backup will be kept. This changes the saves used by all three builds.</p>`
}

function paint():void{
  updateNotice()
  if(!dialog.open)return
  const expanded=dialog.querySelector<HTMLDetailsElement>('#lib-backups details')?.open
  dialog.innerHTML=`<header><div><b>Updates & saves</b><small>ASTRAL Launcher 1.2.5</small></div>
    <button aria-label="Close" type="button" class="lib-x" data-dismiss ${working?'disabled':''}>${close}</button></header>
    <main>${prompt?`<section class="lib-review">${review(prompt)}<progress hidden></progress></section>`:`
      <div class="lib-tabs">
        <button type="button" data-mode="versions" aria-pressed="${mode==='versions'}">Builds &amp; mods</button>
        <button type="button" data-mode="saves" aria-pressed="${mode==='saves'}">Saved games</button>
      </div>
      ${mode==='versions'?versions():saves()}`}
    </main><footer><span role="status" class="${problem?'err':''}">${esc(status || (mode==='versions'?'Downloads require your approval.':'Save changes apply on your next launch.'))}</span>
    ${prompt?`<button type="button" class="btn sm" data-back ${working?'disabled':''}>Cancel</button>
      <button type="button" class="btn sm primary" data-confirm ${working?'disabled':''}>${prompt.kind==='mod'?'Download':prompt.kind==='download'?'Download & install':'Confirm'}</button>`:
      mode==='versions'?`<button type="button" class="btn sm primary" data-scan ${scanning||working?'disabled':''}>${scanning?'Checking…':'Check now'}</button>`:
      `${info.shared&&!info.initialized?'<button class="btn sm primary" type="button" data-save="on">Prepare shared saves</button>':''}<button class="btn sm" type="button" data-dismiss>Done</button>`}
    </footer>`
  if(expanded)dialog.querySelector('#lib-backups details')?.setAttribute('open','')
}

function report(text:string,err=false):void{
  status=text
  problem=err
  paint()
}
async function scan():Promise<void>{
  if(scanning||working)return
  scanning=true
  modOffer=undefined
  modError=''
  errors.clear()
  releases.clear()
  report('')
  const modsCheck=invoke<ModUpdate|null>('scan_mod_updates').then(r=>{modOffer=r}).catch(e=>{modError='Homestead · '+String(e)})
  await Promise.all(ids.map(async id=>{
    if((id==='fork'&&info.privatePreview)||(id==='larp'&&(!selectedGpu||info.larpInstallIssue)))return
    try{releases.set(id,await invoke<Release>('scan_channel',id==='larp'?{id,larpGpu:selectedGpu}:{id}))}
    catch(e){errors.set(id,String(e))}
  }))
  await modsCheck
  scanning=false
  if(!prompt && mode==='versions')report(errors.size?'Some checks failed. Local builds are still available.':'',!!errors.size)
  else updateNotice()
}

export function openLibrary(tab:'versions'|'saves'='versions'):void{
  if(tab==='versions')reviewed=true
  mode=tab
  if(mode==='saves')void loadBackups()
  prompt=null
  if(!dialog.open)dialog.showModal()
  report('')
}

async function confirmAction(a:Action):Promise<void>{
  if(model.blocked())throw Error('Exit the game and finish other operations first.')
  working=true
  report(a.kind==='mod'?'Checking the publisher’s signature…':a.kind==='download'?'Verifying release…':'Backing up saves…')
  try{
    await model.flush()
    if(a.kind==='mod'){
      const {version,sha256}=a.release
      try{
        await invoke('update_homestead',{version,sha256})
      }catch(error){
        modOffer=undefined
        modError='Homestead · Check again to retry. Your previous files were kept.'
        prompt=null
        throw error
      }
      modOffer={...a.release,installed:version,newer:false}
      status='Homestead '+version+' verified. Open Mods and choose Enable.'
      await model.refreshMods()
    }else if(a.kind==='download'){
      const {id,version,sha256}=a.release
      const restart=await invoke<boolean>('install_channel',{id,version,sha256})
      model.builds.splice(0,model.builds.length,...await invoke<Item[]>('astral_builds'))
      if(id==='larp')info.larpInstalledGpu=a.release.larpGpu??null
      releases.set(id,{...a.release,newer:false,gpuSwitch:false})
      refreshOnClose=true
      status=restart?'Installed. Close and reopen ASTRAL to finish.':'Installed. Close this panel to refresh Home.'
    }else{
      info=await invoke<Info>('manage_saves',{action:a.action})
      void loadBackups()
      refreshOnClose=true
      status='Save selection updated. Close this panel to refresh Home.'
    }
    prompt=null
  }finally{working=false;paint()}
}

export async function prepareLibrary(options:Model):Promise<void>{
  model=options
  info=await invoke<Info>('library_info')
  selectedGpu=initialGpu(info)
  dialog=document.createElement('dialog')
  dialog.id='lib-window'
  dialog.setAttribute('aria-label','Updates and saves')
  document.body.append(dialog)
  dialog.addEventListener('cancel',e=>{if(working)e.preventDefault()})
  dialog.addEventListener('close',()=>{
    const refresh=refreshOnClose
    refreshOnClose=false
    if(refresh)void model.refresh?.()
    updateNotice()
  })
  dialog.addEventListener('change',e=>{
    if(e.target instanceof HTMLSelectElement&&e.target.id==='lib-gpu')selectTarget(e.target.value)
  })
  dialog.addEventListener('click',async e=>{
    const button=e.target instanceof Element?e.target.closest('button'):null
    if(!button||working)return
    const d=button.dataset
    try{
      if('import' in d){dialog.close();model.importSaves();return}
      if('dismiss' in d){dialog.close();return}
      if(d.project==='vodka'||d.project==='larp'){await invoke('open_link',{name:d.project==='vodka'?'vodka-releases':'larpcity-releases'});return}
      if('history' in d){await invoke('open_link',{name:'astral-history'});return}
      if('scan' in d){await scan();return}
      if('startup' in d){
        working=true
        try{info=await invoke<Info>('set_startup_checks',{enabled:!info.startupChecks})}
        finally{working=false}
        report(info.startupChecks?'Startup checks enabled.':'Startup checks off. Use Check now at any time.')
        dialog.querySelector<HTMLButtonElement>('[data-startup]')?.focus()
        return
      }
      if(d.mode){
        mode=d.mode==='saves'?'saves':'versions'
        if(mode==='saves')void loadBackups()
      }
      if('back' in d)prompt=null
      if(d.updateMod==='homestead' && modOffer?.newer && !scanning)prompt={kind:'mod',release:modOffer}
      if(d.fetch){
        const release=releases.get(d.fetch as ID)
        if((release?.newer||release?.gpuSwitch)&&!scanning&&
          (release.id!=='larp'||(selectedGpu&&release.larpGpu===selectedGpu)))prompt={kind:'download',release}
      }
      if(d.save)prompt={kind:'save',action:d.save as ID|'off'|'on'}
      if('confirm' in d&&prompt){await confirmAction(prompt);return}
      report('')
    }catch(error){report(String(error),true)}
  })
  await listen<ModTransfer>('homestead-transfer',({payload:p})=>{
    if(!working||!dialog.open||prompt?.kind!=='mod')return
    const meter=dialog.querySelector('progress')
    if(meter){
      meter.hidden=false
      meter.setAttribute('aria-label','Homestead download')
      meter.max=p.size
      meter.value=p.received
    }
    const label=dialog.querySelector('[role=status]')
    if(label)label.textContent=transferText(p)
  })
  await listen<Transfer>('channel-transfer',({payload:p})=>{
    if(!working||!dialog.open)return
    const meter=dialog.querySelector('progress')
    if(meter){meter.hidden=false;meter.max=p.size;meter.value=p.received}
    const label=dialog.querySelector('[role=status]')
    if(label)label.textContent=p.received===p.size?'Checking files…':pretty(p.received)+' of '+pretty(p.size)
  })
}
export function checkAtStartup():void{
  if(startupChecked)return
  startupChecked=true
  if(info.startupChecks && info.startupDue)void scan()
  else {
    reviewed=true
    for(const r of info.pending||[])if(r.newer&&(r.id!=='larp'||(selectedGpu&&selectedGpu===r.larpGpu)))releases.set(r.id,r)
    if(info.pendingMod?.newer)modOffer=info.pendingMod
    updateNotice()
  }
}


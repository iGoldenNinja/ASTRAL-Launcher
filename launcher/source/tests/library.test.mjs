import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'

import {Script} from 'node:vm'
import ts from 'typescript'

const source=readFileSync(new URL('../src/library.ts',import.meta.url),'utf8')

test('Update actions work without a linked repository or account',()=>{
  for(const name of ['confirm','back','fetch','scan','dismiss','save']){
    const controls = [...source.matchAll(new RegExp('<button [^>]*data-'+name+'[^>]*>', 'g'))]
    assert.ok(controls.length)
    for(const [button] of controls)assert.match(button,/type="button"/)
  }
  assert.doesNotMatch(source,/set_repository|lib-repo|Save source/)
  assert.match(source,/data-startup/)
})
test('Only the explicit confirmation branch can request installation',()=>{
  assert.equal(source.match(/'install_channel'/g)?.length,1)
  const start=source.indexOf('async function confirmAction')
  const end=source.indexOf('export async function prepareLibrary')
  assert.match(source.slice(start,end),/'install_channel',\{id,version,sha256\}/)
  assert.match(source,/if\('confirm' in d&&prompt\)\{await confirmAction\(prompt\)/)
  assert.match(source,/if\(info.startupChecks && info.startupDue\)void scan\(\)/)
})


// Execute the real inventory renderer and defer the read-only IPC in memory.
test('Saved games shows the newest backup inventory and handles missing or unreadable copies',async()=>{
  const tree=ts.createSourceFile('library.ts',source,ts.ScriptTarget.Latest)
  const render=tree.statements.filter(node=>
    (ts.isFunctionDeclaration(node)&&['loadBackups','backupList','saves'].includes(node.name?.text))||
    (ts.isVariableStatement(node)&&['names','pretty','ids'].includes(node.declarationList.declarations[0].name.getText(tree))))
  const js=ts.transpileModule(render.map(node=>node.getText(tree)).join('\n'),{
    compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.None}
  }).outputText
  const pending=[]
  const panel={innerHTML:''}
  const state={
    backups:null,backupRequest:0,info:{shared:true,initialized:true,savePath:'data'},
    esc:s=>s.replaceAll('&','&amp;').replaceAll('<','&lt;'),
    invoke:cmd=>new Promise((resolve,reject)=>{assert.equal(cmd,'session_backups');pending.push({resolve,reject})}),
    dialog:{querySelector:id=>{assert.equal(id,'#lib-backups');return panel}}
  }
  new Script(js).runInNewContext(state)
  assert.match(state.saves(),/Reading automatic backups/)
  const stale=state.loadBackups()
  const latest=state.loadBackups()
  const stats={limit:10,byteLimit:2147483648,automaticBytes:1572864,totalBytes:5242880,incomplete:false}
  pending[1].resolve({path:'G:\\A & B',...stats,sessions:[
    {folder:'latest',id:'fork',stamp:1740000000000,bytes:1048576},
    {folder:'older',id:'larp',stamp:1730000000000,bytes:524288},
  ]})
  await latest
  pending[0].reject('<late>')
  await stale
  assert.match(panel.innerHTML,/All save backups.*5\.0 MiB/)
  assert.match(panel.innerHTML,/2 of 10 · 1\.5 MiB of 2\.00 GiB/)
  assert.match(panel.innerHTML,/two newest copies/)
  const partial=state.backupList({...stats,path:'folder',sessions:[],incomplete:true})
  assert.match(partial,/At least 5\.0 MiB/)
  assert.match(partial,/Partial totals/)
  assert.match(partial,/\.astral-retired-/)
  assert.match(panel.innerHTML,/ASTRAL · [^<]+<\/b>.*G:\\A &amp; B\\latest.*LARP · /s)
  assert.ok(state.saves().includes(panel.innerHTML))
  assert.match(state.backupList({...stats,path:'folder',automaticBytes:0,sessions:[]}),/No automatic backups yet/)
  const failed=state.loadBackups()
  pending[2].reject('<unavailable>')
  await failed
  assert.match(panel.innerHTML,/Could not list automatic backups\. &lt;unavailable>/)
  assert.doesNotMatch(state.saves(),/\\latest/)
})

test('Cancel clears the selected release and a later confirmation must be explicit',async()=>{
  const handlers={}, installs=[]
  class Element {
    constructor(dataset){this.dataset=dataset}
    closest(){return this}
  }
  const dialog={
    open:false, showModal(){this.open=true},setAttribute(){},querySelector(){return null},
    addEventListener(event,callback){handlers[event]=callback}
  }
  const builds=['fork','vodka','larp'].map(id=>({id,version:'1.0.0',installed:true,active:id==='fork'}))
  const release={id:'vodka',filename:'test.zip',sha256:'7'.repeat(64),version:'2.0.0',size:1024,newer:true,url:''}
  const context={
    Element, document:{body:{append(){}},createElement:()=>dialog,querySelector:()=>null},
    listen:async()=>{},esc:String,strokeIcon:()=>'',exports:{},
    invoke:async(cmd,input)=>{
      if(cmd==='library_info')return {startupChecks:true,shared:true,savePath:'',initialized:true}
      if(cmd==='install_channel'){installs.push({...input});return false}
      if(cmd==='astral_builds')return [...builds]
      throw Error(cmd)
    }
  }
  const js=ts.transpileModule(source.replace(/^import .*$/gm,'')+'\nexport {releases}',
    {compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText
  new Script(js).runInNewContext(context)
  const library=context.exports
  await library.prepareLibrary({builds,blocked:()=>false,flush:async()=>{}})
  library.releases.set('vodka',release)
  library.openLibrary()
  const click=dataset=>handlers.click({target:new Element(dataset)})
  await click({fetch:'vodka'})
  assert.match(dialog.innerHTML,/data-confirm/)
  await click({back:''})
  assert.doesNotMatch(dialog.innerHTML,/data-confirm/)
  await click({confirm:''})
  assert.deepEqual(installs,[])
  await click({fetch:'vodka'})
  await click({confirm:''})
  assert.deepEqual(installs,[{id:'vodka',version:'2.0.0',sha256:release.sha256}])
})

async function updateHarness({checks=true,due=true,installed=true,offline=false,pending=[],pendingMod=null,mod=null,modOffline=false,adapters=[{gpu:"nvidia",name:"RTX 5080"}],switchGpu=false,privatePreview=false}={}){
  const handlers={},calls=[],notifications={hidden:true},badge={hidden:true}
  const builds=['fork','vodka','larp'].map(id=>({id,version:'1.1.4',installed:id==='fork'&&installed,active:id==='fork'}))
  const release={id:'fork',filename:'astral-portable-v2-win64.zip',sha256:'b'.repeat(64),version:'1.1.5',size:25000000,newer:installed,url:'https://github.com/iGoldenNinja/ASTRAL-Launcher/releases/tag/v1.1.5'}
  const info={privatePreview,larpAdapters:adapters,larpInstalledGpu:"nvidia",startupChecks:checks,startupDue:due,pending,pendingMod,shared:true,initialized:true,savePath:''}
  class Element{
    constructor(dataset){this.dataset=dataset}
    closest(){return this}
  }
  const dialog={open:false,showModal(){this.open=true},setAttribute(){},querySelector:()=>null,
    addEventListener(key,fn){handlers[key]=fn}}
  const context={
    HTMLSelectElement:Element,Element,document:{body:{append(){}},createElement:()=>dialog,
      querySelector:s=>s==='#h-available'?notifications:s==='#h-library i'?badge:null},
    strokeIcon:()=>'',esc:String,listen:async()=>{},exports:{},
    invoke:async(cmd,input)=>{
      calls.push({cmd,...input})
      if(cmd==='library_info')return info
      if(cmd==='open_link')return
      if(cmd==='scan_mod_updates'){
        if(modOffline)throw Error('Publisher unavailable')
        return mod
      }
      if(cmd==='update_homestead')return
      if(cmd==='scan_channel'){
        if(input.id==='larp'&&switchGpu)return {...release,id:'larp',version:'1.4.0',filename:'larp-v1.4.0-amd-windows-amd-FULL.zip',newer:false,gpuSwitch:true,larpGpu:input.larpGpu}
        if(offline)throw Error('offline')
        return input.id==='fork'?release:{...release,id:input.id,newer:false}
      }
      if(cmd==='set_startup_checks')return {...info,startupChecks:input.enabled}
      if(cmd==='install_channel')return true
      if(cmd==='astral_builds')return builds.map(b=>({...b,version:b.id==='fork'?release.version:b.version}))
      throw Error(cmd)
    }
  }
  const js=ts.transpileModule(source.replace(/^import .*$/gm,''),
    {compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText
  new Script(js).runInNewContext(context)
  const lib=context.exports
  await lib.prepareLibrary({builds,blocked:()=>false,flush:async()=>{},refreshMods:async()=>{calls.push({cmd:'refresh'})}})
  lib.checkAtStartup()
  lib.checkAtStartup()
  await new Promise(resolve=>setImmediate(resolve))
  return {lib,calls,dialog,badge,notifications,release,select:value=>handlers.change({target:Object.assign(new Element({}),{id:'lib-gpu',value})}),click:dataset=>handlers.click({target:new Element(dataset)})}
}

test('Release history opens the fixed website only on demand and never installs',async()=>{
  const {lib,calls,dialog,click}=await updateHarness({checks:false})
  lib.openLibrary()
  assert.match(dialog.innerHTML,/manual rollback/)
  assert.ok(!calls.some(c=>c.cmd==='open_link'))
  await click({history:''})
  assert.deepEqual(calls.filter(c=>c.cmd==='open_link'),[{cmd:'open_link',name:'astral-history'}])
  assert.ok(!calls.some(c=>c.cmd==='install_channel'||c.cmd==='scan_channel'))
})

test('A startup offer stays quiet until the player approves the exact ASTRAL release',async()=>{
  const {lib,calls,dialog,badge,notifications,release,click}=await updateHarness()
  assert.deepEqual(calls.filter(c=>c.cmd==='scan_channel').map(c=>c.id),['fork','vodka','larp'])
  assert.ok(!dialog.open && !badge.hidden && !notifications.hidden)
  assert.match(notifications.textContent,/ASTRAL Launcher 1\.1\.5/)
  lib.openLibrary()
  await click({fetch:'fork'})
  assert.match(dialog.innerHTML,/Install ASTRAL Launcher 1\.1\.5/)
  assert.ok(dialog.innerHTML.includes(release.sha256))
  await click({back:''})
  assert.ok(!calls.some(c=>c.cmd==='install_channel'))
  await click({fetch:'fork'})
  await click({confirm:''})
  assert.deepEqual(calls.filter(c=>c.cmd==='install_channel'),[
    {cmd:'install_channel',id:'fork',version:release.version,sha256:release.sha256}])
  assert.ok(badge.hidden)
  assert.match(dialog.innerHTML,/reopen ASTRAL/)
  const reload=await updateHarness({due:false,pending:[release]})
  assert.equal(reload.calls.length,1)
  assert.ok(reload.notifications.hidden && !reload.badge.hidden)
})

test('Opt out prevents automatic requests, manual checks still work and service failures stay silent',async()=>{
  const off=await updateHarness({checks:false,due:false})
  assert.equal(off.calls.length,1)
  off.lib.openLibrary()
  assert.match(off.dialog.innerHTML,/aria-checked="false"/)
  await off.click({scan:''})
  assert.equal(off.calls.filter(c=>c.cmd==='scan_channel').length,3)
  await off.click({startup:''})
  assert.deepEqual(off.calls.at(-1),{cmd:'set_startup_checks',enabled:true})
  assert.match(off.dialog.innerHTML,/aria-checked="true"/)
  const rejected=await updateHarness({offline:true})
  assert.ok(!rejected.dialog.open && rejected.notifications.hidden && rejected.badge.hidden)
  rejected.lib.openLibrary()
  assert.match(rejected.dialog.innerHTML,/Check unavailable/)
  assert.ok(!rejected.calls.some(c=>c.cmd==='install_channel'))
  const broken=await updateHarness({installed:false})
  broken.lib.openLibrary()
  assert.match(broken.dialog.innerHTML,/Engine missing/)
  assert.match(broken.dialog.innerHTML,/Extract the complete ASTRAL ZIP/)
})

test('Home setup and game errors take precedence over update banners',()=>{
  const css=readFileSync(new URL('../src/library.css',import.meta.url),'utf8')
  assert.match(css,/#app-frame:has\(#notice:not\(\[hidden\]\)\) #h-available \{display:none\}/)
  assert.match(css,/#app-frame:not\(\.is-home\) #h-available/)
})

test('Homestead appears under Mods with separate approval, retained offers and no build change',async()=>{
  const mod={installed:'0.3.0',version:'0.3.1',size:80059869,sha256:'d'.repeat(64),newer:true}
  const {lib,calls,dialog,badge,notifications,click}=await updateHarness({mod})
  assert.equal(calls.filter(c=>c.cmd==='scan_mod_updates').length,1)
  assert.equal(badge.textContent,'2')
  assert.ok(!dialog.open && !notifications.hidden)
  assert.match(notifications.textContent,/Homestead 0\.3\.1/)
  lib.openLibrary()
  assert.match(dialog.innerHTML,/Auto updates only appear for ASTRAL supported mods\./)
  assert.match(dialog.innerHTML,/data-update-mod="homestead"/)
  await click({updateMod:'homestead'})
  assert.match(dialog.innerHTML,/Download Homestead 0\.3\.1/)
  assert.ok(dialog.innerHTML.includes(mod.sha256))
  await click({back:''})
  assert.equal(calls.filter(c=>c.cmd==='update_homestead').length,0)
  const reload=await updateHarness({due:false,pendingMod:mod})
  assert.equal(reload.calls.length,1)
  assert.equal(reload.badge.textContent,'1')
  assert.ok(!reload.badge.hidden && reload.notifications.hidden)
  await click({updateMod:'homestead'})
  await click({confirm:''})
  assert.deepEqual(calls.filter(c=>c.cmd==='update_homestead'),[
    {cmd:'update_homestead',version:mod.version,sha256:mod.sha256}])
  assert.equal(calls.filter(c=>c.cmd==='refresh').length,1)
  assert.equal(calls.filter(c=>c.cmd==='install_channel').length,0)
  assert.equal(badge.textContent,'1')
  assert.doesNotMatch(dialog.innerHTML,/data-update-mod=/)
})

test('Disabled checks, missing mod and unreachable publisher do not interrupt other updates',async()=>{
  const disabled=await updateHarness({checks:false,due:false})
  assert.equal(disabled.calls.length,1)
  disabled.lib.openLibrary()
  await disabled.click({scan:''})
  assert.equal(disabled.calls.filter(c=>c.cmd==='scan_mod_updates').length,1)
  assert.match(disabled.dialog.innerHTML,/Install Homestead from Mods/)
  assert.doesNotMatch(disabled.dialog.innerHTML,/data-update-mod=/)
  const offline=await updateHarness({modOffline:true})
  assert.ok(!offline.dialog.open)
  assert.match(offline.notifications.textContent,/ASTRAL Launcher/)
  offline.lib.openLibrary()
  assert.match(offline.dialog.innerHTML,/Publisher unavailable/)
  assert.match(offline.dialog.innerHTML,/data-fetch="fork"/)
  assert.doesNotMatch(offline.dialog.innerHTML,/data-update-mod=/)
})

test('First install replaces the empty Mods hint without enabling background checks',async()=>{
  const {lib,dialog,click,calls}=await updateHarness({checks:false,due:false})
  lib.openLibrary()
  await click({scan:''})
  const count=calls.length
  assert.match(dialog.innerHTML,/Install Homestead from Mods/)
  lib.syncHomestead(true,'0.3.0')
  assert.doesNotMatch(dialog.innerHTML,/Install Homestead from Mods/)
  assert.match(dialog.innerHTML,/Installed 0\.3\.0/)
  assert.match(dialog.innerHTML,/Use Check now/)
  assert.equal(calls.length,count)
})

test('LARP requests the detected vendor only and requires a choice on hybrid and unknown systems',async()=>{
  for(const gpu of ['nvidia','amd','arc']){
    const h=await updateHarness({adapters:[{gpu,name:gpu}]})
    assert.equal(h.calls.find(c=>c.cmd==='scan_channel'&&c.id==='larp').larpGpu,gpu)
    assert.ok(!h.calls.some(c=>c.cmd==='install_channel'))
  }
  for(const adapters of [[],[{gpu:'nvidia',name:'RTX'},{gpu:'amd',name:'Radeon'}]]){
    const h=await updateHarness({adapters})
    h.lib.openLibrary()
    assert.match(h.dialog.innerHTML,/Choose graphics card/)
    assert.ok(!h.calls.some(c=>c.id==='larp'))
    h.select('bogus')
    await h.click({scan:''})
    assert.ok(!h.calls.some(c=>c.id==='larp'))
    h.select('amd')
    await h.click({scan:''})
    assert.equal(h.calls.find(c=>c.id==='larp').larpGpu,'amd')
  }
})
test('LARP same-version change is explicitly reviewed, a new GPU invalidates the offer',async()=>{
  const h=await updateHarness({adapters:[{gpu:'amd',name:'Radeon'}],switchGpu:true})
  h.lib.openLibrary()
  assert.match(h.dialog.innerHTML,/Switch to AMD Radeon/)
  await h.click({fetch:'larp'})
  assert.match(h.dialog.innerHTML,/without changing the version/)
  await h.click({back:''})
  h.select('arc')
  await h.click({fetch:'larp'})
  assert.doesNotMatch(h.dialog.innerHTML,/data-confirm/)
  assert.ok(!h.calls.some(c=>c.cmd==='install_channel'))
  h.select('amd')
  await h.click({scan:''})
  await h.click({fetch:'larp'})
  await h.click({confirm:''})
  assert.equal(h.calls.filter(c=>c.cmd==='install_channel'&&c.id==='larp').length,1)
})

test('a private launcher does not poll for or offer the public ASTRAL package',async()=>{
  const h=await updateHarness({privatePreview:true})
  h.lib.openLibrary()
  assert.ok(!h.calls.some(c=>c.id==='fork'))
  assert.match(h.dialog.innerHTML,/Private test build/)
  assert.ok(!h.dialog.innerHTML.includes('data-fetch="fork"'))
})

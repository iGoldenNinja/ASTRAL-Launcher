import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {setImmediate as tick} from 'node:timers/promises'
import {Script} from 'node:vm'
import test from 'node:test'
import ts from 'typescript'

// Test the TS selection model with no native filesystem or DOM dependencies.
function script(file) {
  const text=readFileSync(new URL('../src/'+file+'.ts',import.meta.url),'utf8')
  return new Script(ts.transpileModule(text,{
    compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS},
  }).outputText,{filename:file+'.ts'})
}
const ui=script('ui'), saves=script('startupSaves')
function load(invoke=()=>assert.fail('Unexpected IPC'),document={}) {
  const escapeExports={}, exports={}
  ui.runInNewContext({exports:escapeExports,require:()=>({})})
  const mocks={
    './ui':escapeExports,
    './i18n':{t:text=>text},
    './horizon':{strokeIcon:()=>'<svg></svg>'},
    './startupSaves.css':{},
    '@tauri-apps/api/core':{invoke},
  }
  saves.runInNewContext({exports,require:id=>mocks[id],document})
  return exports
}

function sample() {
  return {
    build:'fork', shared:true, capacity:32, used:1, selected:'latest', selectedLabel:'Latest', unavailable:false,
    slots:[
      {id:'slot-a',number:0,auto:false,title:'<test>&"quote"',modified:1700000000,story:''},
      {id:'slot-b',number:15,auto:true,title:'Autosaved',modified:1700100000,story:''},
      {id:'slot-c',number:4,auto:false,title:'',modified:0,story:'story-a'},
    ],
    stories:[{id:'story-a',label:'My first story',created:1700100100}],
  }
}
function host() {return {blocked:()=>false,changed:()=>{},fail:assert.fail}}

test('Home and Saves distinguish a repeat pin, blank prologue and continuing story',()=>{
  const {renderSaveData,startupSummary}=load()
  const data=sample()
  assert.equal(startupSummary(data).short,'')
  const pin={...data,selected:'slot-a',selectedLabel:'Manual 01 · Old mission'}
  assert.equal(startupSummary(pin).short,'Pinned · Manual 01 · Old mission')
  assert.match(renderSaveData(pin),/Start a new copy on every Play/)
  const story={...data,selected:'story-a',selectedLabel:pin.selectedLabel}
  assert.equal(startupSummary({...story,slots:[]}).short,'New Prologue')
  assert.equal(startupSummary(story).short,'Continue latest')
  const save={id:'slot-z',number:15,auto:true,title:'New <mission>',modified:1712000000,story:'story-a'}
  story.slots.push(save)
  assert.equal(startupSummary(story).short,'Continue · New <mission>')
  assert.match(renderSaveData(story),/Continue latest · New &lt;mission&gt; · Story created/)
  assert.doesNotMatch(renderSaveData(story),/Old mission/)
  story.slots.push({...save,id:'slot-zz',title:'Also new'})
  assert.equal(startupSummary(story).short,'Continue latest')
  assert.equal(startupSummary({...story,unavailable:true}).short,'Choose a save')
})

test('Startup saves sort by recency, show real SARC numbers, and safely render titles',()=>{
  const data=sample(), {renderSaveData}=load()
  const html=renderSaveData(data)
  assert.ok(html.indexOf('SARC0015')<html.indexOf('SARC0000'))
  assert.match(html,/Autosave[\s\S]+SARC0015[\s\S]+sv-latest/)
  assert.match(html,/Manual 01[\s\S]+SARC0000/)
  assert.match(html,/Manual 05[\s\S]+SARC0004/)
  assert.match(html,/Date unavailable/)
  assert.match(html,/&lt;test&gt;&amp;&quot;quote&quot;/)
  assert.doesNotMatch(html,/<test>/)
  assert.match(html,/data-slot="latest" aria-pressed="true"/)
  assert.match(html,/Open folder/)
  assert.match(html,/Continue latest/)
  assert.equal(data.slots[0].id,'slot-a')
})

test('A full story library blocks pins and new Prologues while preserving Latest and Continue',()=>{
  const data={...sample(),used:32}, {saveBlock,renderSaveData}=load()
  assert.equal(saveBlock(data),'')
  assert.equal(saveBlock({...data,selected:'story-a'}),'')
  assert.match(saveBlock({...data,selected:'slot-c',unavailable:true}),/No room/)
  assert.match(saveBlock({...data,unavailable:true}),/unavailable/)
  assert.equal((renderSaveData(data).match(/data-full disabled/g) || []).length,4)
  assert.match(renderSaveData({...data,selected:'story-a'}),/data-slot="story-a"\s+aria-pressed="true"/)
})

test('A build switch ignores late replies from the previous library and fails closed on read errors',async()=>{
  let complete
  const stale=new Promise(resolve=>{complete=resolve})
  const replies=[stale,{...sample(),build:'larp',shared:false,selected:'story-a'},null,sample()]
  const {StartupSaves}=load(cmd=>{assert.equal(cmd,'save_library');return replies.shift()})
  const model=new StartupSaves()
  model.init(host())
  assert.match(model.blocked,/Checking/)
  await model.refresh(true)
  complete(sample())
  await tick()
  assert.match(model.render(),/LARP profile/)
  assert.equal(model.blocked,'')
  await model.refresh()
  assert.match(model.blocked,/retry/)
  await model.refresh()
  assert.equal(model.blocked,'')
  assert.match(model.render(),/Shared across builds/)
})

test('Blocked actions and unknown IDs perform no writes or exports, including while IPC is pending',async()=>{
  const calls=[]
  let resolve
  const {StartupSaves}=load((cmd,{id}={})=>{
    if(cmd==='save_library')return sample()
    calls.push([cmd,id])
    if(cmd==='select_startup_save')return new Promise(done=>{resolve=done})
  })
  const model=new StartupSaves(), hooks=host()
  model.init(hooks)
  await tick()
  hooks.blocked=()=>true
  await model.choose('story-a')
  await model.openFolder('story-a')
  hooks.blocked=()=>false
  await model.openFolder('slot-c')
  await model.choose('slot-does-not-exist')
  await model.choose('latest')
  assert.deepEqual(calls,[])
  await model.openFolder('story-a')
  const pending=model.choose('story-a')
  assert.ok(model.writing && model.blocked)
  await model.choose('latest')
  await model.openFolder('story-a')
  resolve({...sample(),selected:'story-a'})
  await pending
  assert.equal(model.blocked,'')
  assert.deepEqual(calls,[['open_story_folder','story-a'],['select_startup_save','story-a']])
})

test('Cancel or lock during confirmation never creates a story or pin',async()=>{
  let closed
  const dialog={setAttribute(){},addEventListener(_,cb){closed=cb},showModal(){},remove(){}}
  const document={createElement:()=>dialog,body:{append(){}}}
  const {StartupSaves}=load(cmd=>{assert.equal(cmd,'save_library');return sample()},document)
  const model=new StartupSaves(), hooks=host()
  model.init(hooks)
  await tick()
  const cancel=model.choose('slot-a')
  assert.match(dialog.innerHTML,/Pin this save/)
  dialog.returnValue='no'
  closed()
  await cancel
  const busy=model.choose('prologue')
  assert.match(dialog.innerHTML,/Start a new Prologue/)
  hooks.blocked=()=>true
  dialog.returnValue='yes'
  closed()
  await busy
  assert.equal(model.blocked,'')
})

test('After a failed selection the launcher reads back the authoritative choice before Play',async()=>{
  const data=sample(), failures=[]
  let calls=0
  const {StartupSaves}=load(cmd=>{
    if(cmd==='save_library'){
      calls++
      return {...data,ignored:2}
    }
    assert.equal(cmd,'select_startup_save')
    data.selected='story-a'
    data.selectedLabel='My first story'
    throw Error('Rescan interrupted')
  })
  const model=new StartupSaves()
  model.init({...host(),fail:error=>failures.push(error.message)})
  await tick()
  await model.choose('story-a')
  assert.equal(calls,2)
  assert.deepEqual(failures,['Rescan interrupted'])
  assert.equal(model.blocked,'')
  assert.match(model.render(),/data-slot="story-a"\s+aria-pressed="true"/)
  assert.match(model.render(),/2 saves belong to a different player/)
})

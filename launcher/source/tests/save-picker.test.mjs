import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { setImmediate as tick } from 'node:timers/promises'
import { Script } from 'node:vm'
import ts from 'typescript'

// Exercise the launcher handlers with deferred IPC and no native dialogs or file access.
const main = ts.createSourceFile('main.ts', readFileSync(new URL('../src/main.ts', import.meta.url), 'utf8'), ts.ScriptTarget.Latest)
const names = ['essentialsPending', 'refreshSetup', 'refreshPcChecks', 'refreshSaveSources', 'renderSaves', 'saveImportBlocked', 'renderDiscovery', 'discoveryHint', 'setNotice', 'runAction', 'changePath', 'savePath']
const handlers = main.statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(handlers.length, names.length)
const script = new Script(ts.transpileModule(handlers.map(node => node.getText(main)).join('\n'), {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None },
}).outputText, { filename: 'main.ts:save-picker' })

const automatic = { dataDir: 'source', label: 'Automatic', slots: 1, chosen: false }
const chosen = { ...automatic, label: 'Chosen folder', chosen: true }

function fixture() {
  const requests = []
  const state = {
    startupSaves:{writing:false,blocked:"",refresh(){},sync(){}}, isBusyProcess:()=>false, runtimeBusy:false, modsBusy:false, saveReviewOpen:false, saveSummary: () => 'Shared', confirmSaveCopy: async () => true,
    edition: () => "vodka", saveFolder: dir => dir, buildDetails: { vodka: ["VODKA"] }, switching: false, externalGame: null,
    config: { paths: { dataDir: 'A' }, launch: {} }, tab: 'Setup', requests,
    setupLoading: false, setupBusy: null, setupResults: {}, saveSources: [automatic],
    savesExtra: null, saveSourcesRequest: 0, saveSourcesNotice: undefined, notice: undefined,
    updateInstalling: false, updateRevision: 0, cacheEdit: undefined, pathStates: { cacheDir: { state: 'ok' } },
    settingsRequest: 0, pathFields: [], icons: {},
    settingValue: () => '', t: (key, arg) => 'translated ' + key.replace('{0}',String(arg)), tx: key => key.replaceAll('&','&amp;'), esc: String, backendText: String,
    el() {}, renderNotice() {}, updateSetupBadge() {}, flushPendingWrites() {}, saveConfig() {},
    refreshSettings() {}, refreshReady() {}, renderPane() { state.html = state.renderSaves() },
    open: async () => state.pick,
    invoke(command, args) {
      const request = Promise.withResolvers()
      requests.push({ command, args, ...request })
      return request.promise
    },
  }
  script.runInNewContext(state)
  state.renderPane()
  return state
}

async function browse(s, path) {
  s.pick = path
  const done = s.runAction('saves-browse')
  await tick()
  const scan = s.requests.at(-1)
  assert.equal(scan.command, 'find_saves')
  assert.equal(scan.args.extra, path)
  assert.doesNotMatch(s.html, /data-action="saves-import"/)
  return { scan, done }
}

test('a pick during startup reports a miss despite automatic saves, then clears only its own warning', async () => {
  const s = fixture()
  const startup = s.refreshSetup()
  const [checks, old] = s.requests
  const bad = await browse(s, 'invalid')
  bad.scan.resolve([automatic])
  await bad.done
  assert.match(s.notice.text, /^translated No saves found in that folder/)
  assert.match(s.html, /Automatic/)
  const good = await browse(s, 'source')
  good.scan.resolve([chosen])
  await good.done
  assert.equal(s.notice, undefined)
  old.resolve([])
  checks.resolve([])
  await startup
  assert.match(s.html, /Chosen folder/)
  assert.equal(s.notice, undefined)

  const stale = await browse(s, 'older')
  const latest = await browse(s, 'newer')
  s.setNotice('unrelated', true)
  latest.scan.resolve([chosen])
  await latest.done
  stale.scan.reject('stale error')
  await stale.done
  assert.equal(s.notice.text, 'unrelated')
  assert.match(s.html, /Chosen folder/)
})

test('validation finishing on Setup replaces the destination immediately and rejects old buttons', async () => {
  const s = fixture()
  s.tab = 'Settings'
  const change = s.changePath('dataDir', 'B')
  s.tab = 'Setup'
  assert.match(s.html, /data-destination="A"/)
  const stale = s.refreshSaveSources()
  const [validation, oldScan] = s.requests
  const save = Promise.withResolvers()
  s.saveConfig = () => save.promise
  validation.resolve()
  await tick()
  assert.match(s.html, />B<\/bdi>/)
  assert.doesNotMatch(s.html, /data-action="saves-import"/)
  const fresh = s.requests.at(-1)
  assert.equal(fresh.command, 'find_saves')
  assert.equal(fresh.args.dataDir, 'B')
  fresh.resolve([automatic])
  await tick()
  oldScan.resolve([])
  await stale
  assert.match(s.html, /data-destination="B"/)
  await s.runAction('saves-import', { dataset: { source: 'source', destination: 'A' } })
  assert.equal(s.requests.length, 3)
  save.resolve()
  await change
})

test('import success and late errors belong only to the original source and destination', async () => {
  const s = fixture()
  const button = { dataset: { source: 'source', destination: 'A' } }
  const imported = s.runAction('saves-import', button)
  await tick()
  const first = s.requests.at(-1)
  assert.equal(first.command, 'import_saves')
  assert.equal(first.args.dataDir, 'A')
  assert.equal(first.args.source, automatic)
  first.resolve('imported into A')
  await imported
  assert.match(s.html, /imported into A/)
  const late = s.runAction('saves-import', button)
  await tick()
  const second = s.requests.at(-1)
  const change = s.changePath('dataDir', 'B')
  s.requests.at(-1).resolve()
  await change
  s.requests.at(-1).resolve([automatic])
  await tick()
  assert.doesNotMatch(s.html, /imported into A/)
  second.reject('late failure for A')
  await late
  assert.doesNotMatch(s.html, /late failure for A/)
  s.config.paths.dataDir = 'A'
  assert.match(s.renderSaves(), /late failure for A/)
  s.saveSources = [{ ...automatic, dataDir: 'different source' }]
  assert.doesNotMatch(s.renderSaves(), /late failure for A/)
})

test('declining the complete save-folder replacement leaves both directories alone', async () => {
  const s=fixture()
  s.confirmSaveCopy=async()=>false
  await s.runAction('saves-import',{dataset:{source:'source', destination:'A'}})
  assert.equal(s.requests.length,0)
})
test('verified essential packages unlock startup without optional add-ons', () => {
  const s=fixture()
  s.packages=[]
  assert.deepEqual([...s.essentialsPending()],['agility','sdl'])
  s.packages=[{id:'agility',status:'Verified'},{id:'sdl',status:'Installed'}]
  assert.deepEqual([...s.essentialsPending()],['sdl'])
  s.packages[1].status='Verified'
  assert.deepEqual([...s.essentialsPending()],[])
  s.edition=()=>'larp'
  s.packages=[]
  assert.deepEqual([...s.essentialsPending()],[])
})

test('LARP startup also discovers saves and reports cross-drive choices without importing', async () => {
  const s = fixture()
  s.edition=()=>'larp'
  s.tab='Play'
  s.config.paths.gameDir='D:/Games/Story'
  s.config.paths.dataDir='H:/ASTRAL/data'
  const hint = {}
  s.el=id=>id==='save-discovery-hint'?hint:undefined
  const pending=s.refreshSetup()
  assert.equal(s.requests.length,1)
  const scan=s.requests[0]
  assert.equal(scan.command,'find_saves')
  assert.equal(scan.args.dataDir,'H:/ASTRAL/data')
  assert.equal(scan.args.gameDir,'D:/Games/Story')
  scan.resolve([{...automatic,dataDir:'C:/People/Demo/AppData/Local/larp/data'},
                {...automatic,dataDir:'V:/Games/VODKA/app/data'}])
  await pending
  assert.equal(s.startupSaves.discovered,2)
  assert.match(hint.textContent,/Save folders found · 2/)
  assert.equal(s.requests.length,1)
  s.tab='Saves'
  assert.match(s.renderDiscovery(),/VODKA &amp; LARP saves/)
  await s.runAction('review-sources')
  assert.match(s.renderDiscovery(),/V:\/Games\/VODKA\/app\/data/)
  assert.match(s.renderDiscovery(),/data-action="saves-rescan"/)
  assert.match(s.renderDiscovery(),/data-action="saves-browse"/)
  assert.equal(s.requests.length,1)
})

test('rescan clears a disconnected pick and stale confirmations cannot replace a profile',async()=>{
  const s=fixture()
  s.tab='Saves'
  s.savesExtra='Q:/old-profile'
  s.saveReviewOpen=true
  const answer=Promise.withResolvers()
  s.confirmSaveCopy=()=>answer.promise
  const action=s.runAction('saves-import',{dataset:{source:'source',destination:'A'}})
  const refresh=s.runAction('saves-rescan')
  assert.equal(s.requests[0].args.extra,null)
  assert.match(s.renderDiscovery(),/Looking for VODKA and LARP/)
  assert.doesNotMatch(s.renderDiscovery(),/data-action="saves-import"/)
  s.requests[0].resolve([automatic])
  await refresh
  answer.resolve(true)
  await action
  assert.equal(s.requests.length,1)
  assert.equal(s.startupSaves.discovered,1)
  s.externalGame='ASTRAL'
  assert.match(s.renderSaves(),/data-destination="A" disabled/)
  await s.runAction('saves-import',{dataset:{source:'source',destination:'A'}})
  assert.equal(s.requests.length,1)
})

test('game path changes start a new search, even from onboarding',async()=>{
  const s=fixture()
  s.tab='Play'
  s.refreshBindings=async()=>{}
  s.bindingsRevision=0
  s.bindingsState=undefined
  s.bindingsLoading=false
  s.capturingBind=null
  const change=s.changePath('gameDir','Z:/My games')
  s.requests[0].resolve()
  await tick()
  const search=s.requests.find(item=>item.command==='find_saves')
  assert.equal(search.args.gameDir,'Z:/My games')
  search.resolve([])
  await change
  assert.equal(s.startupSaves.discovered,0)
  assert.match(s.discoveryHint(),/pick a folder/)
})

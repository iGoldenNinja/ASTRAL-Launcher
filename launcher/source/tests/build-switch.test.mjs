import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { setImmediate as tick } from 'node:timers/promises'
import { Script } from 'node:vm'
import ts from 'typescript'

const main = ts.createSourceFile('main.ts', readFileSync(new URL('../src/main.ts', import.meta.url), 'utf8'), ts.ScriptTarget.Latest)
const select = main.statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === 'changeBuild')
const switchBuild = new Script(ts.transpileModule(select.getText(main), {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None },
}).outputText)

function fixture() {
  const old = { paths: { larpExe: 'fork.exe' } }
  const next = { paths: { larpExe: 'stock.exe' } }
  const canvas = { inert: false, setAttribute() {}, removeAttribute() {} }
  const runtime = Promise.withResolvers()
  const replacements = []
  const noOp = () => {}
  const context = {
    config: old, boot: {config: old}, builds: [
      {id: 'fork', active: true, installed: true}, {id: 'vodka', active: false, installed: true},
    ],
    edition: () => context.builds.find(b => b.active).id,
    startupSaves:{writing:false,blocked:"",refresh(){}}, tab: 'Play', switching: false, updateInstalling: false, isBusyProcess: () => false,
    runtimeBusy: false, modsBusy: false, setupBusy: false, externalGame: null,
    lastSaveFailure: undefined, calls: [], updateRevision: 0, runtimeRequest: 0, settingsRequest: 0,
    bindingsRevision: 0, modsRequest: 0, saveSourcesRequest: 0,
    flushPendingWrites: async () => context.calls.push('flush'),
    async invoke(cmd, args) {
      context.calls.push(cmd)
      if (cmd === 'astral_select') {
        assert.equal(args.id, 'vodka')
        if (context.rejected) throw Error('missing executable')
        return next
      }
      assert.equal(cmd, 'runtime_status')
      assert.equal(args.larpExe, next.paths.larpExe)
      return runtime.promise
    },
    inspectPaths: async paths => { assert.equal(paths, next.paths); return {} },
    pathsReady: () => true, essentialsPending: () => [],
    document: { documentElement: { dataset: {} }, createElement: () => ({ content: { querySelector: x => x } }) },
    el: id => id === 'canvas' ? canvas : id === 'pane' ? {
      querySelector: key => ({replaceWith: value => { assert.equal(key, value); replacements.push(key) }}),
    } : null,
    ShaderStats: class {}, setNotice: error => { context.error = error },
    closePanels: noOp, renderPlay: () => '', updateFactsBar: noOp, updateSetupBadge: noOp, updateChrome: noOp,
    refreshSettings: noOp, refreshBindings: noOp, refreshSetup: noOp,
  }
  switchBuild.runInNewContext(context)
  return { context, canvas, runtime, replacements, old, next }
}

test('build selection waits for paths and runtimes without reloading the home background', async () => {
  const {context:c, canvas, runtime, replacements, old, next} = fixture()
  const pending = c.changeBuild('vodka')
  await tick()
  assert.equal(canvas.inert, true)
  assert.equal(c.config, old)
  assert.equal(c.edition(), 'fork')
  await c.changeBuild('vodka')
  assert.deepEqual(c.calls, ['flush', 'astral_select', 'runtime_status'])
  runtime.resolve([])
  await pending
  assert.equal(c.error, undefined)
  assert.equal(c.edition(), 'vodka')
  assert.equal(c.config, next)
  assert.equal(c.boot.config, next)
  assert.equal(c.document.documentElement.dataset.build, 'vodka')
  assert.equal(c.ready, true)
  assert.equal(canvas.inert, false)
  assert.deepEqual(replacements, ['.h-launch', '#h-builds', '.h-live', '#h-quick', '.h-strip'])
})

test('an unavailable runtime keeps the old selection and unlocks the window', async () => {
  const {context:c, canvas, old, replacements} = fixture()
  c.rejected = true
  await c.changeBuild('vodka')
  assert.match(c.error.message, /missing executable/)
  assert.equal(c.edition(), 'fork')
  assert.equal(c.config, old)
  assert.equal(canvas.inert, false)
  assert.equal(c.switching, false)
  assert.equal(replacements.length, 0)
})

test('an unsaved change or a running game prevents a native build switch', async () => {
  const {context:c, canvas} = fixture()
  c.externalGame = 'vodka.exe'
  await c.changeBuild('vodka')
  assert.deepEqual(c.calls, [])
  c.externalGame = null
  c.lastSaveFailure = {error: Error('write failed')}
  await c.changeBuild('vodka')
  assert.deepEqual(c.calls, ['flush'])
  assert.equal(c.error, c.lastSaveFailure.error)
  assert.equal(canvas.inert, false)
})

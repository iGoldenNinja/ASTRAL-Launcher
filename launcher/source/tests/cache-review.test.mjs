import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { setImmediate as tick } from 'node:timers/promises'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'

const source = readFileSync(new URL('../src/cacheReview.ts', import.meta.url), 'utf8')
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
})

function setup(overrides = {}) {
  const calls = []
  class El {
    constructor(tag) { this.tag = tag }
    children = []
    style = {}
    listeners = {}
    setAttribute(k,v) { this[k] = v }
    append(...args) { this.children.push(...args) }
    replaceChildren(...args) { this.children = args }
    addEventListener(k,f) { this.listeners[k] = f }
    focus() {}
    showModal() { this.open = true }
    close() { this.open = false; this.listeners.close() }
    remove() { body.children = [] }
    nodes() { return [this, ...this.children.flatMap(c => c.nodes())] }
  }
  const body = new El('body')
  const document = { body, createElement: tag => new El(tag), getElementById: id => body.nodes().find(el => el.id === id) }
  const older = { name: 'bucket', token: 'one', bytes: 1024, version: '32.0.1.1', installed: '32.0.1.2', restoring: false }
  const inventory = {
    build: 'larp', path: 'F:\\ASTRAL & test\\caches\\larp', partial: false,
    shaders: 0, pipelines: 1024, streaming: 0, images: 0, other: 0, folders: [older], ...overrides,
  }
  const invoke = async (name, params) => {
    calls.push([name, params])
    if (name === 'cache_inventory' && overrides.custom) throw Error('Use a managed folder to review storage')
    if (name === 'cache_inventory') return inventory
    if (name === 'cache_quarantine') {
      assert.equal(Object.keys(params).join(','), 'token')
      assert.equal(params.token, inventory.folders[0].token)
      inventory.folders = [{ ...older, token: 'two', restoring: true, name: 'astral-held-bucket' }]
      return
    }
    assert.fail('Unexpected IPC')
  }
  const t = (s,...args) => s.replace(/\{(\d+)\}/g, (_,i) => args[i])
  const exports = {}
  runInNewContext(outputText, { document, exports, require: () => ({ t, invoke }) })
  const find = label => body.nodes().find(e => e.tag==='button' && e.textContent===label)
  return { show: exports.showCacheReview, body, calls, find }
}

test('Storage review requires an explicit click after preview, and restore uses a fresh token', async () => {
  const { show, body, calls, find } = setup()
  await show()
  await show()
  assert.equal(body.children.length,1)
  find('Set aside…').onclick()
  find('Back').onclick()
  assert.deepEqual(calls.map(([n])=>n),['cache_inventory'])
  find('Set aside…').onclick()
  find('Set aside folder').onclick()
  await tick()
  assert.deepEqual(calls.map(([n])=>n),['cache_inventory','cache_quarantine','cache_inventory'])
  find('Restore…').onclick()
  find('Restore folder').onclick()
  await tick()
  assert.equal(calls[3][1].token,'two')
  find('Close').onclick()
  assert.equal(body.children.length,0)
})

test('Shared, unscoped and unreadable cache data remains read only', async () => {
  for(const build of ['fork','vodka','larp']) {
    const { show, find, calls } = setup({ build, partial:build==='larp' })
    await show()
    assert.equal(find('Set aside…'),undefined)
    assert.equal(find('Restore…'),undefined)
    find('Close').onclick()
    assert.equal(calls.length,1)
  }
})


test('Full rescan is an explicit one-time ASTRAL preparation action', async () => {
  for (const build of ['fork','larp','vodka']) {
    const {show,find,calls} = setup({build})
    let fired=0
    await show(()=>fired++)
    assert.equal(fired,0)
    const scan=find('Rescan all archives')
    if (build==='fork') {
      scan.onclick()
      scan.onclick()
      assert.equal(fired,1)
    } else assert.equal(scan,undefined)
    assert.deepEqual(calls.map(([n])=>n),['cache_inventory'])
  }
  const off=setup({build:'fork'})
  await off.show()
  assert.equal(off.find('Rescan all archives').disabled,true)
})

test('Custom ASTRAL paths still allow explicit full preparation without file management', async () => {
  const {show,find,calls}=setup({build:'fork',custom:true})
  let count=0
  await show(()=>count++)
  assert.equal(count,0)
  assert.equal(find('Set aside…'),undefined)
  assert.equal(find('Restore…'),undefined)
  find('Rescan all archives').onclick()
  assert.equal(count,1)
  assert.deepEqual(calls.map(([n])=>n),['cache_inventory'])
})

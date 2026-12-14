import assert from 'node:assert/strict'
import test from 'node:test'
import { registerHooks } from 'node:module'
import { setImmediate as turn } from 'node:timers/promises'

// Run the real TypeScript and Tauri invocation path. CSS is handled by Vite
// when packaged, so there is no stylesheet to load in these Node tests.
registerHooks({
  load(url, context, next) {
    if (url.endsWith('/shaderLimit.css')) return { format: 'module', source: '', shortCircuit: true }
    return next(url, context)
  },
})

class Input {
  style = { setProperty() {} }
  hasAttribute(name) { return name === 'data-shader-cores' }
  setAttribute(name, value) { this[name] = value }
}

async function fixture(testId, invoke) {
  const ui = await import('../src/shaderLimit.ts?' + testId)
  const inputs = [new Input(), new Input()]
  const controls = inputs.map(input => {
    const parts = { '[data-shader-cores]': input, '.shader-count': {}, '.shader-hint': {}, '.shader-issue': {} }
    return { querySelector(name) { return parts[name] } }
  })
  globalThis.window = { __TAURI_INTERNALS__: { invoke } }
  globalThis.HTMLInputElement = Input
  let input
  globalThis.document = {
    addEventListener(type, fn) {
      assert.equal(type, 'input')
      assert.equal(input, undefined)
      input = fn
    },
    querySelectorAll(name) { assert.equal(name, '.shader-limit'); return controls },
  }
  await ui.initShaderLimit()
  await ui.initShaderLimit() // listeners survive shell/theme remounts
  return {
    ui, inputs, controls,
    set(n) { inputs[0].valueAsNumber = n; input({ target: inputs[0] }) },
  }
}

test('preselection and live slider share confirmed state through rapid changes and errors', async () => {
  const calls = []
  const first = Promise.withResolvers()
  const { ui, inputs, controls, set } = await fixture('rapid', (command, { cores }) => {
    assert.equal(command, 'shader_cpu_limit')
    calls.push(cores)
    if (cores === 6) return first.promise
    if (cores === 2) throw Error('Read-only settings')
    return { total: 8, cores: cores ?? 8 }
  })
  for (const where of ['preset', 'live']) {
    const markup = ui.shaderLimitControl(where)
    assert.ok(markup.includes('for="shader-cpu-' + where + '"'))
    assert.match(markup, /type="range" min="1" max="8" step="1"/)
  }
  for (const n of [0, 9, NaN, 2.5, 6, 5, 4]) set(n)
  assert.deepEqual(calls, [null, 6])
  assert.equal(inputs[1].value, '4')
  first.resolve({ total: 8, cores: 6 })
  await turn()
  assert.deepEqual(calls, [null, 6, 4])
  assert.equal(inputs[1]['aria-valuetext'], '4 of 8 physical cores')
  set(2)
  await turn()
  assert.equal(inputs[0].value, '4')
  assert.equal(controls[1].querySelector('.shader-issue').hidden, false)
  set(8)
  await turn()
  assert.equal(inputs[1].value, '8')
  assert.equal(controls[0].querySelector('.shader-issue').hidden, true)
})

test('single-core or unsupported systems do not try to write a limit', async () => {
  for (const total of [0, 1]) {
    const { inputs, set } = await fixture('limited' + total, (_, { cores }) => {
      assert.equal(cores, null)
      return { total, cores: total }
    })
    assert.ok(inputs.every(input => input.disabled))
    set(1)
  }
})


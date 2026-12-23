import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { LAUNCHER_LANGUAGES, setLanguage, t } from '../src/i18n.ts'
import { runtimePlan, vendor } from '../src/runtimePlan.ts'

registerHooks({
  resolve(specifier, context, next) {
    return next(/^(\.\/locales\/|\.\/(controls|ui|i18n)$)/.test(specifier) ? specifier + '.ts' : specifier, context)
  },
})
const { renderMods, renderTrainer, trainerHint, transferText, updateModMeter } = await import('../src/mods.ts')

function fixture() {
  return {
    folders: [{ path: 'mods', default: true }, { path: 'other', fromEnv: true }],
    mods: [
      { name: '<x>&.asi', enabled: true, path: 'mods/<x>&.asi', folder: 'mods', shadowed: true },
      { name: 'a.dll', enabled: true, path: 'other/a.dll', folder: 'other', conflict: true },
    ],
    warnings: ['<script>bad()</script>'],
    noMods: true,
    vise: { enabled: true, canToggle: false, pluginsDir: 'plugins', scriptsDir: 'scripts', watch: false,
      plugins: [{ name: 'vise-luau.asi', enabled: false }], scripts: [{ name: 'one.luau', enabled: true }] },
  }
}
const inputs = html => html.match(/<input[^>]*>/g) ?? []

test('Mods safely renders every language and keeps file actions tied to their original paths', async () => {
  globalThis.document = { documentElement: {} }
  for (const [language] of LAUNCHER_LANGUAGES.slice(1)) {
    await setLanguage(language)
    const html = renderMods(fixture(), 'other', false, false)
    assert.ok(html.includes(t('Native mods')))
    assert.ok(html.includes(t('Inactive')))
    assert.ok(html.includes(t('Live reload is off.')))
    assert.ok(html.includes('LARP_NO_MODS=1'))
    assert.doesNotMatch(html, /<x>|<script>/)
    assert.match(html, /&lt;x&gt;&amp;\.asi/)
    const switches = inputs(html)
    assert.equal(switches.length, 6)
    assert.deepEqual(switches.map(s => s.includes(' disabled')), [true, false, true, true, false, false])
    const key = switches[1].match(/data-mod="([^"]+)"/)[1]
    assert.deepEqual(JSON.parse(decodeURIComponent(key)), { kind: 'file', path: 'mods/<x>&.asi' })
  }
  await setLanguage('en')
})

test('busy state prevents changes but leaves browsing and refresh available', () => {
  const list = fixture()
  const html = renderMods(list, 'other', false, true)
  assert.ok(inputs(html).every(input => input.includes(' disabled')))
  for (const kind of ['default', 'extra', 'plugins', 'scripts']) assert.ok(html.includes('id="mods-open-' + kind + '"'))
  assert.match(html, /data-action="mods-clear" disabled/)
  assert.match(html, /data-action="mods-browse" disabled/)
  assert.match(html, /data-action="mods-refresh">/)
  assert.match(renderMods({ ...list, vise: null, mods: [] }, '', false, false), /No native mods found/)
})

test('trainer is opt-in and conflicts never prevent an explicit disable', () => {
  const toggle = html => html.match(/<button id="trainer-toggle"[^>]*>/)[0]
  const fresh = renderTrainer('ready', false, false)
  assert.match(toggle(fresh), /aria-label="Enable ASTRAL Trainer"/)
  assert.doesNotMatch(toggle(fresh), /disabled/)
  assert.match(fresh, /F4 .*RB .*R1/)
  assert.match(fresh, /Back up first/)
  for (const reason of [undefined, 'build', 'game', 'nativeOff', 'policy', 'custom', 'adjacent', 'package', 'storage']) {
    assert.ok(trainerHint(reason))
    assert.match(toggle(renderTrainer(reason, false, false)), /disabled/)
    const suspended = renderTrainer(reason, true, false)
    assert.match(suspended, /Trainer suspended/)
    assert.doesNotMatch(toggle(suspended), /disabled/)
    assert.match(toggle(suspended), /aria-label="Disable ASTRAL Trainer"/)
    assert.match(toggle(renderTrainer(reason, true, true)), /disabled/)
  }
  assert.match(toggle(renderTrainer('ready', false, true)), /disabled/)
})

test('trainer controls and callout have localized labels in every language', async () => {
  globalThis.document = { documentElement: {} }
  for (const [language] of LAUNCHER_LANGUAGES.slice(1)) {
    await setLanguage(language)
    const html = renderTrainer('ready', false, false)
    assert.ok(html.includes(t('Trainer guide')))
    assert.ok(html.includes(t('Enable')))
    if (language !== 'en') assert.notEqual(t('Check out Mods → for our new trainer menu'), 'Check out Mods → for our new trainer menu')
    assert.match(t('Check out Mods → for our new trainer menu'), /[→←]/)
  }
  await setLanguage('en')
})

const packages = ['agility', 'sdl', 'dlss', 'dlss-int8', 'dlss-rr', 'streamline', 'mfg', 'fsr', 'xess']
  .map(id => ({ id, status: 'Verified' }))
const settings = { upscaler: 'default', generator: 'default', generation: 'off', int8: false, rr: 'off', unlocker: false }
test('only recommend packages needed by the selected GPU and features', () => {
  const plan = (vendorId, overrides) => runtimePlan(packages, { vendorId }, { ...settings, ...overrides }).recommended.map(p => p.id)
  assert.deepEqual(plan(0x1002), ['agility', 'sdl', 'fsr'])
  assert.deepEqual(plan(0x1002, { upscaler: 'dlss', generator: 'dlss', generation: '2x', unlocker: true }), ['agility', 'sdl', 'fsr'])
  assert.deepEqual(plan(0x8086, { upscaler: 'xess' }), ['agility', 'sdl', 'xess'])
  assert.deepEqual(plan(0x10de, { upscaler: 'off' }), ['agility', 'sdl'])
  assert.deepEqual(plan(0x10de, { rr: 'on', int8: true, generation: '3x', unlocker: true }),
    ['agility', 'sdl', 'dlss', 'dlss-int8', 'dlss-rr', 'streamline', 'mfg'])
  assert.equal(vendor({ vendorId: 0x1002, gpu: 'NVIDIA' }), 'amd')
  assert.equal(vendor({ gpu: 'Intel Arc' }), 'intel')
  assert.equal(vendor(), 'unknown')
})
test('an installed package with a mismatched hash still needs repair', () => {
  const altered = packages.map(p => ({ ...p, status: p.id === 'fsr' ? 'Installed' : p.id === 'mfg' ? 'Missing' : p.status }))
  const plan = runtimePlan(altered, { vendorId: 0x1002 }, settings)
  assert.deepEqual(plan.pending.map(p => p.id), ['fsr'])
  assert.equal(plan.verified, 2)
})

test('Homestead is below Trainer, download is separate and no PengVIn plugin is offered', () => {
  const list = { ...fixture(), trainer: 'ready', homestead: { installed: false, state: 'ready' } }
  let html = renderMods(list, '', false, false)
  assert.ok(html.indexOf('trainer-title') < html.indexOf('homestead-title'))
  assert.match(html, /id="homestead-download"/)
  assert.doesNotMatch(html, /homestead-toggle|Random Weather/)
  list.homestead.installed = true
  html = renderMods(list, '', false, false)
  assert.match(html, /id="homestead-toggle"/)
  assert.doesNotMatch(html, /homestead-download/)
  assert.match(html, /Downloaded · Off/)
})

test('Homestead can always be switched off after a conflict or missing download', () => {
  for (const state of ['build','nativeOff','game','policy','custom','adjacent']) {
    const list = { ...fixture(), trainer: 'build', homestead: { installed: true, state } }
    let html = renderMods(list, '', false, false, false, false)
    assert.match(html, /id="homestead-toggle"[^>]* disabled/)
    list.homestead.installed = false
    html = renderMods(list, '', false, false, false, true)
    assert.doesNotMatch(html, /id="homestead-toggle"[^>]* disabled/)
    assert.match(html, /Suspended/)
    html = renderMods(list, '', false, true, false, true)
    assert.match(html, /id="homestead-toggle"[^>]* disabled/)
  }
})

test('Homestead transfer uses real bytes, distinguishes verification and resets on retry', () => {
  const list = { ...fixture(), homestead: { installed: false, version: '0.3.0', state: 'ready', size: 80059869 } }
  const p = { received: 40029935, size: 80059869, verifying: false }
  const downloading = renderMods(list, '', false, true, false, false, true, p)
  assert.match(downloading, /50% · 38.2 \/ 76.4 MiB/)
  assert.match(downloading, /data-mod-meter.*max="80059869" value="40029935"/)
  assert.doesNotMatch(downloading, /homestead-toggle/)
  const waiting = renderMods(list, '', false, true, false, false, true)
  assert.match(waiting, /0% · 0.0 \/ 76.4 MiB/)
  const failed = renderMods(list, '', false, false)
  assert.doesNotMatch(failed, /data-mod-meter|Verifying/)
  const elements = { '[data-mod-meter]':{}, '[data-mod-size]':{}, '#homestead-download':{} }
  const ui = {querySelector: selector => elements[selector]}
  updateModMeter(ui, p)
  assert.equal(elements['[data-mod-meter]'].value, p.received)
  updateModMeter(ui, { ...p, received: p.size, verifying:true })
  assert.match(elements['[data-mod-size]'].textContent, /^Verifying · 100%/)
  assert.match(elements['#homestead-download'].textContent, /Verifying/)
  assert.equal(transferText({ ...p, size:0 }), 'Connecting…')
  assert.match(transferText({ ...p, received: p.size+1 }), /^99%/)
})

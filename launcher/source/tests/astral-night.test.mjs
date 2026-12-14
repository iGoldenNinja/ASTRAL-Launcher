import assert from 'node:assert/strict'
import test from 'node:test'
import { readFileSync } from 'node:fs'
import {
  applyThemeToDocument, buildThemeForPreset, detectActivePreset, getPreset,
  hasCustomTokenOverrides, resolveEffectiveTokens, THEME_TOKENS,
} from '../src/palette.ts'

test('Astral Night round trips and applies a matching native and CSS palette', () => {
  const theme = JSON.parse(JSON.stringify(buildThemeForPreset('astral-night')))
  assert.equal(theme.preset, 'astral-night')
  assert.equal(detectActivePreset(theme), 'astral-night')
  assert.equal(hasCustomTokenOverrides(theme), false)
  const colors = resolveEffectiveTokens(theme)
  const css = readFileSync(new URL('../src/theme.css', import.meta.url), 'utf8')
  const night = css.match(/:root\[data-theme="astral-night"\]\s*\{([^}]*)\}/)?.[1]
  assert.match(night, /color-scheme:\s*dark/)
  const tokens = Object.fromEntries([...night.matchAll(/--([a-z-]+):\s*(#[a-f0-9]{6});/g)].map(([, k, v]) => [k, v]))
  assert.deepEqual(tokens, colors)
  assert.equal(Object.keys(colors).length, THEME_TOKENS.length)
  const rust = readFileSync(new URL('../src-tauri/src/process.rs', import.meta.url), 'utf8')
  const overlay = rust.match(/"astral-night"\s*=>\s*"obsidian;([^"]+)"/)?.[1]
  // The in-game renderer has its own foreground treatment on accent surfaces.
  const { 'accent-fg': _, ...game } = colors
  assert.deepEqual(Object.fromEntries(overlay.split(';').map(s => s.split('='))), game)
})

test('Theme changes remove old overrides and switch the document scheme', (t) => {
  const custom = new Map()
  const root = {
    dataset: {},
    style: { setProperty: (k, v) => custom.set(k, v), removeProperty: k => custom.delete(k) },
  }
  const original = globalThis.document
  globalThis.document = { documentElement: root }
  t.after(() => {
    if (original === undefined) delete globalThis.document
    else globalThis.document = original
  })
  const night = buildThemeForPreset('astral-night')
  night.colors.accent = '#C693E4'
  assert.ok(hasCustomTokenOverrides(night))
  applyThemeToDocument(night)
  assert.equal(custom.get('--accent'), '#c693e4')
  assert.equal(root.dataset.scheme, 'dark')
  applyThemeToDocument(buildThemeForPreset('astral'))
  assert.equal(root.dataset.theme, 'astral')
  assert.equal(root.dataset.scheme, 'light')
  assert.equal(custom.size, 0)
  assert.equal(getPreset('astral').tokens.accent, '#7272f6')
  for (const name of ['astral-night','astral','ember','paper','ink','obsidian']) {
    const theme = buildThemeForPreset(name)
    assert.equal(detectActivePreset(theme), name)
    applyThemeToDocument(theme)
    assert.equal(root.dataset.theme, name)
    assert.equal(root.dataset.scheme, getPreset(name).scheme)
  }
})

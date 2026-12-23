import { icons } from './controls'
import { t } from './i18n'
import { esc, renderSwitch } from './ui'

type ModFile = { name: string; enabled: boolean; conflict: boolean }
type NativeMod = ModFile & { path: string; folder: string; shadowed: boolean; viaViceHook: boolean }
type Vise = {
  enabled: boolean; canToggle: boolean; pluginsDir: string; scriptsDir: string
  watch: boolean; plugins: ModFile[]; scripts: ModFile[]
}
export interface ModList {
  folders: { path: string; exists: boolean; default: boolean; fromEnv: boolean }[]
  mods: NativeMod[]
  noMods: boolean
  trainer?: 'ready' | 'build' | 'game' | 'nativeOff' | 'policy' | 'custom' | 'adjacent' | 'package' | 'storage'
  homestead?: { installed: boolean; state: ModList['trainer']; version?: string; sha256?: string; size?: number }
  warnings: string[]
  vise: Vise | null
}

// Each row is bound to the exact file shown. A rescan or reordering never
// retargets a click to another file at the same position.
export type ModChange =
  | { kind: 'native' | 'vise' }
  | { kind: 'file'; path: string }
  | { kind: 'plugin' | 'script'; name: string }

export function trainerHint(state: ModList['trainer']): string {
  switch (state) {
    case 'ready': return ''
    case 'nativeOff': return t('Enable Native mods below after checking your mod list.')
    case 'policy': return 'LARP_NO_MODS=1'
    case 'custom': return t('Remove the extra mods folder selection to use the trainer.')
    case 'adjacent': return t('Disable adjacent plugins first, including any other ViceHook.')
    case 'storage': case 'package': return t('Trainer files could not be verified. Reinstall this release in an empty folder.')
    default: return t('Requires ASTRAL 1.2.4 or VODKA 0.8.1 and game 1.0.2.1.')
  }
}

export function renderTrainer(state: ModList['trainer'], enabled: boolean, busy: boolean): string {
  const hint = trainerHint(state)
  const action = enabled ? t('Disable') : t('Enable')
  const blocked = busy || (!enabled && state !== 'ready')
  return `<section class="card trainer-card" aria-labelledby="trainer-title">
    <div class="trainer-top">
      <div class="trainer-title"><i aria-hidden="true"></i><h2 id="trainer-title">ASTRAL Trainer</h2>
        ${enabled ? `<small>${esc(hint ? t('Trainer suspended') : t('Enabled'))}</small>` : ''}
      </div>
      <div class="mod-buttons">
        <button class="btn sm ghost" data-action="open-link" data-link="astral-trainer">${esc(t('Trainer guide'))}</button>
        <button id="trainer-toggle" class="btn sm ${enabled ? '' : 'primary'}" data-action="trainer-toggle"
          aria-label="${esc(action)} ASTRAL Trainer" aria-describedby="trainer-note" ${blocked ? 'disabled' : ''}>${esc(action)}</button>
      </div>
    </div>
    <p class="trainer-keys">${esc(t('In game, press F4 or hold RB / R1 and tap D-pad Down.'))}</p>
    <p class="setting-desc" id="trainer-note">${esc(t('Story only. Back up first. Changes can persist in saves.'))}</p>
    ${hint || busy ? `<p class="trainer-help" role="status">${esc(busy ? t('Use the next launch to apply this setting.') : hint)}</p>` : ''}
  </section>`
}

export type ModTransfer = { received: number; size: number; verifying: boolean }

export function transferText(p: ModTransfer): string {
  if (!Number.isSafeInteger(p.size) || p.size <= 0 || !Number.isSafeInteger(p.received)) return 'Connecting…'
  const done = Math.max(0, Math.min(p.received, p.size))
  const size = (n: number) => (n / 1048576).toFixed(1)
  if (p.verifying) return 'Verifying · 100% · ' + size(p.size) + ' MiB'
  return Math.min(99, Math.floor(100 * done / p.size)) + '% · ' + size(done) + ' / ' + size(p.size) + ' MiB'
}

export function updateModMeter(container: ParentNode, p: ModTransfer): void {
  const meter = container.querySelector<HTMLProgressElement>('[data-mod-meter]')
  const label = container.querySelector<HTMLElement>('[data-mod-size]')
  if (!meter || !label) return
  meter.hidden = false
  meter.max = Math.max(1, p.size)
  meter.value = p.received
  label.textContent = transferText(p)
  if (p.verifying) {
    const button = container.querySelector<HTMLButtonElement>('#homestead-download')
    if (button) button.textContent = 'Verifying…'
  }
}

export function renderHomestead(info: ModList['homestead'], enabled: boolean, busy: boolean, downloading: boolean, progress?: ModTransfer): string {
  const state = info?.state
  const installed = info?.installed === true
  const action = enabled ? t('Disable') : t('Enable')
  const hint = state === 'build' || state === 'game'
    ? 'Select ASTRAL 1.2.4 or VODKA 0.8.1 / 0.9.0 with story build 1.0.2.1.'
    : state === 'custom' ? 'Clear the extra mods folder to use Homestead.' : trainerHint(state)
  const canEnable = !busy && installed && state === 'ready'
  const size = info?.size || 80059869
  const live = progress || { received: 0, size, verifying: false }
  const label = downloading ? info?.version || '0.3.0' : enabled ? canEnable || (busy && installed && !hint) ? t('Enabled') : 'Suspended' : installed ? 'Downloaded · Off' : info?.version || '0.3.0'
  return `<section class="card trainer-card homestead-card" aria-labelledby="homestead-title">
    <div class="trainer-top">
      <div class="trainer-title"><i aria-hidden="true"></i><h2 id="homestead-title">Homestead</h2><small role="status">${installed && info?.version ? esc(info.version)+' · ' : ''}${esc(label)}</small></div>
      <div class="mod-buttons">
        <button class="btn sm ghost" data-action="open-link" data-link="homestead">Project ↗</button>
        ${!installed ? `<button class="btn sm primary" id="homestead-download" data-action="homestead-download" ${busy || !info ? 'disabled' : ''}>${downloading ? live.verifying ? 'Verifying…' : 'Downloading…' : 'Download · '+(size/1048576).toFixed(1)+' MiB'}</button>` : ''}
        ${installed || enabled ? `<button class="btn sm ${enabled ? '' : 'primary'}" id="homestead-toggle" data-action="homestead-toggle"
          aria-label="${esc(action)} Homestead" aria-describedby="homestead-note" ${busy || (!enabled && !canEnable) ? 'disabled' : ''}>${esc(action)}</button>` : ''}
      </div>
    </div>
    ${downloading ? `<div class="mod-meter"><progress data-mod-meter aria-label="Homestead download" max="${live.size}" value="${live.received}"></progress><span data-mod-size role="status">${transferText(live)}</span></div>` : '<p class="trainer-keys">Homes, garages and pets · Press H on foot in free roam.</p>'}
    <p class="setting-desc" id="homestead-note">Native story mod by seven · GTA HUB. Back up your save folder first. Changes apply on the next launch and can persist across slots.</p>
    ${hint && !downloading ? `<p class="trainer-help">${esc(hint)}</p>` : ''}
  </section>`
}

export function renderMods(list: ModList | undefined, extra: string, nativeOff: boolean, busy: boolean, trainer = false, homestead = false, downloading = false, progress?: ModTransfer) {
  const refresh = `<button class="btn sm" id="mods-refresh" data-action="mods-refresh">${icons.refresh}${esc(t('Refresh'))}</button>`
  if (!list) return `<div class="mod-head">${refresh}</div>`
  function folder(kind: string, path: string, title: string) {
    return `<div class="mod-folder">
      <div><strong>${esc(title)}</strong><bdi class="mod-path" dir="ltr">${esc(path)}</bdi></div>
      <button class="btn sm" data-action="mods-open" data-folder="${kind}" id="mods-open-${kind}">${icons.folder}${esc(t('Open folder'))}</button>
    </div>`
  }
  function row(label: string, change: ModChange, checked: boolean, note = '', locked = false) {
    const key = encodeURIComponent(JSON.stringify(change))
    return `<label class="mod-row"><span><bdi>${esc(label)}</bdi>${note ? `<small>${esc(note)}</small>` : ''}</span>
      ${renderSwitch('mod', key, label, checked, busy || locked)}</label>`
  }
  const disabled = nativeOff || list.noMods
  const paused = t('Inactive')
  const conflict = t('File conflict')
  const native = list.folders.map(dir => {
    const kind = dir.default ? 'default' : 'extra'
    const title = dir.fromEnv ? 'LARP_MODS_DIR' : dir.default ? t('Mods folder') : t('Extra mods folder')
    const files = list.mods.filter(file => file.folder === dir.path)
    return folder(kind, dir.path, title) + files.map(file => {
      const note = file.conflict ? conflict : file.shadowed ? t('Duplicate name') : disabled ? paused : file.viaViceHook ? 'ViceHook' : ''
      return row(file.name, { kind: 'file', path: file.path }, file.enabled, note, file.conflict)
    }).join('')
  }).join('')
  const vise = list.vise
  function group(kind: 'plugin' | 'script', path: string, files: ModFile[]) {
    const title = kind === 'plugin' ? t('Plugins') : t('Scripts')
    const inactive = !vise?.enabled || (kind === 'script' &&
      !vise.plugins.some(file => file.enabled && file.name.toLowerCase() === 'vise-luau.asi'))
    return folder(kind + 's', path, title) + files.map(file =>
      row(file.name, { kind, name: file.name }, file.enabled, file.conflict ? conflict : inactive ? paused : '', file.conflict),
    ).join('')
  }
  const visePanel = vise ? `
    <section class="card">
      ${row('VISE', { kind: 'vise' }, vise.enabled, vise.canToggle ? '' : t('Check the VISE installation.'), !vise.canToggle)}
      ${group('plugin', vise.pluginsDir, vise.plugins)}
      ${group('script', vise.scriptsDir, vise.scripts)}
      ${vise.scripts.length ? `<p class="setting-desc">${esc(t('Scripts require vise-luau.asi.'))} ${vise.watch ? '' : esc(t('Live reload is off.'))}</p>` : ''}
    </section>` : ''
  return `<div class="mods-page">
    ${list.trainer ? renderTrainer(list.trainer, trainer, busy) : ''}
    ${list.homestead ? renderHomestead(list.homestead, homestead, busy, downloading, progress) : ''}
    <div class="mod-head"><p class="setting-desc">${esc(t('Only add mods you trust. Copy .dll or .asi files directly into the mods folder.'))}</p>${refresh}</div>
    ${busy ? `<p class="callout" role="status">${esc(t('Stop the current operation before changing mods.'))}</p>` : ''}
    ${list.warnings.length ? `<details class="mod-warning"><summary>${esc(t('Check your mod folders.'))}</summary>
      ${list.warnings.map(warning => `<bdi class="mod-path">${esc(warning)}</bdi>`).join('')}</details>` : ''}
    <section class="card">
      ${row(t('Native mods'), { kind: 'native' }, !disabled, list.noMods ? 'LARP_NO_MODS=1' : '', list.noMods)}
      ${native || `<p class="setting-desc">${esc(t('Select the game folder and engine.'))}</p>`}
      ${list.mods.length === 0 ? `<p class="setting-desc">${esc(t('No native mods found.'))}</p>` : ''}
      <div class="mod-head">
        <div><strong>${esc(t('Extra mods folder'))}</strong>
          <p class="setting-desc">${esc(t('Optional. Mods here load first.'))}</p>
          ${extra && !list.folders.some(f => f.path === extra) ? `<bdi class="mod-path" dir="ltr">${esc(extra)}</bdi>` : ''}
        </div>
        <div class="mod-buttons">
          ${extra ? `<button id="mods-clear" class="btn sm" data-action="mods-clear" ${busy ? 'disabled' : ''}>${esc(t('Clear'))}</button>` : ''}
          <button id="mods-browse" class="btn sm" data-action="mods-browse" ${busy ? 'disabled' : ''}>${esc(t('Browse'))}</button>
        </div>
      </div>
    </section>
    ${visePanel}
    <div class="mod-head"><p class="setting-desc">${esc(t('Check the console for mods that failed to load.'))}</p>
      <button class="btn sm" data-tab="Console">${esc(t('Console'))}</button></div>
  </div>`
}

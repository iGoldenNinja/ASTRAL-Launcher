import { invoke } from '@tauri-apps/api/core'
import { t } from './i18n'

interface Offer {
  name: string
  token: string
  bytes: number
  version: string
  installed: string
  restoring: boolean
}

interface Inventory {
  build: 'fork' | 'larp' | 'vodka'
  path: string
  partial: boolean
  shaders: number
  pipelines: number
  streaming: number
  images: number
  other: number
  folders: Offer[]
}

function formatBytes(bytes: number): string {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB']
  let unit = 0
  while (bytes >= 1024 && unit < units.length - 1) {
    bytes /= 1024
    unit++
  }
  return `${bytes.toLocaleString(undefined, { maximumFractionDigits: 2 })} ${units[unit]}`
}

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text = '', style = '') {
  const el = document.createElement(tag)
  el.textContent = text
  if (style) el.style.cssText = style
  return el
}

function button(text: string, click: () => void, primary = false) {
  const el = node('button', text)
  el.className = primary ? 'btn sm primary' : 'btn sm'
  el.type = 'button'
  el.onclick = click
  return el
}

const note = 'color:var(--fg-muted);line-height:1.5;font-size:13px'
const row = 'display:flex;justify-content:space-between;align-items:center;gap:12px;padding:7px 0'

export async function showCacheReview(onRescan?: () => void): Promise<void> {
  if (document.getElementById('cache-review')) return
  const dialog = node('dialog', '', 'width:520px;max-height:90vh;overflow:auto')
  dialog.className = 'save-confirm'
  dialog.id = 'cache-review'
  dialog.setAttribute('aria-labelledby', 'cache-review-heading')
  const title = node('h2', t('Cache storage'))
  title.id = 'cache-review-heading'
  const status = node('p', '', note)
  status.setAttribute('role', 'status')
  const body = node('div')
  const actions = node('div', '', 'display:flex;justify-content:flex-end;gap:10px;margin-top:20px')
  const close = button(t('Close'), () => dialog.close())
  actions.append(close)
  dialog.append(title, status, body, actions)
  dialog.addEventListener('close', () => dialog.remove(), { once: true })
  dialog.addEventListener('cancel', e => { if (close.disabled) e.preventDefault() })
  document.body.append(dialog)
  dialog.showModal()

  async function apply(item: Offer) {
    close.disabled = true
    body.replaceChildren()
    actions.replaceChildren(close)
    status.textContent = t('Checking your active build and driver again…')
    try {
      await invoke<void>('cache_quarantine', { token: item.token })
      await refresh(item.restoring ? t('Folder restored.') : t('Folder set aside.'))
    } catch (error) {
      status.textContent = String(error)
      actions.replaceChildren(button(t('Review again'), () => void refresh()), close)
    } finally {
      close.disabled = false
      close.focus()
    }
  }

  function confirm(report: Inventory, item: Offer) {
    const back = button(t('Back'), () => render(report))
    const action = item.restoring ? t('Restore folder') : t('Set aside folder')
    title.textContent = item.restoring ? t('Restore this driver cache?') : t('Set this driver cache aside?')
    status.textContent = t('LARP · Driver {0} · {1}', item.version, formatBytes(item.bytes))
    const message = item.restoring
      ? t('This restores the original folder name. ASTRAL stops if a folder already exists there.')
      : t('ASTRAL adds “astral-held-” to this folder’s name. Your current driver cache stays in place. You can restore the folder here. This step does not free disk space.')
    body.replaceChildren(node('code', report.path + '\\pipelines\\' + item.name), node('p', message, note))
    actions.replaceChildren(back, button(action, () => void apply(item), true))
    dialog.scrollTop = 0
    back.focus()
  }

  function offerRescan() {
    const scan = button(t('Rescan all archives'), () => {
      if (!onRescan || !dialog.open) return
      dialog.close()
      onRescan()
    })
    scan.disabled = !onRescan
    body.append(node('p', t('After restoring or replacing game files, run Prepare Shaders with a full scan. Existing translations are kept.'),note),scan)
    if (!onRescan) body.append(node('p', t('Available when Prepare Shaders is ready.'),note))
  }

  function render(report: Inventory, result = '') {
    const name = { fork: 'ASTRAL', vodka: 'VODKA', larp: 'LARP' }[report.build]
    const sizes: [string, number][] = [
      [t('Translated shaders'), report.shaders],
      [t('Graphics pipelines'), report.pipelines],
      [t('Streaming data'), report.streaming],
      [t('Images'), report.images],
      [t('Other cache files'), report.other],
    ]
    const total = formatBytes(sizes.reduce((sum, [, bytes]) => sum + bytes, 0))
    title.textContent = t('{0} cache', name)
    status.textContent = [result, report.partial ? t('At least {0} · Incomplete scan', total) : total].filter(Boolean).join(' ')
    const list = node('div', '', 'margin-top:12px;font-variant-numeric:tabular-nums')
    for (const [label, bytes] of sizes) {
      const line = node('div', '', row)
      line.append(node('span', label), node('strong', formatBytes(bytes)))
      list.append(line)
    }
    body.replaceChildren(node('code', report.path), list)
    body.append(node('p', report.partial
      ? t('Some cache entries are linked or unreadable. Folder changes are disabled.')
      : t('File sizes include shared data. Actual disk usage may differ.'), note))
    if (report.build === 'larp' && !report.partial && !report.folders.length) {
      body.append(node('p', t('No older driver folders could be safely identified.'), note))
    }
    if (report.build === 'fork') {
      offerRescan()
    }
    const offers = report.build === 'larp' && !report.partial ? report.folders : []
    for (const item of offers) {
      const line = node('div', '', row + ';border-top:1px solid var(--border);margin-top:12px')
      const label = node('div')
      label.append(node('strong', t('Driver {0} · {1}', item.version, formatBytes(item.bytes))),
        node('div', t('Installed driver {0}', item.installed), note))
      line.append(label, button(item.restoring ? t('Restore…') : t('Set aside…'), () => confirm(report, item)))
      body.append(line)
    }
    if (offers.some(item => item.restoring)) {
      body.append(node('p', t('Held folders still use disk space. They are in pipelines with names starting with “astral-held-”.'), note))
    }
    const open = button(t('Open shader cache'), () => {
      void invoke('open_cache', { path: report.path }).catch(error => { status.textContent = String(error) })
    })
    actions.replaceChildren(open, close)
    dialog.scrollTop = 0
  }

  async function refresh(result = '') {
    status.textContent = t('Measuring cache folders…')
    actions.replaceChildren(close)
    try {
      const report = await invoke<Inventory>('cache_inventory')
      if (dialog.open) render(report, result)
    } catch (error) {
      status.textContent = [result, String(error)].filter(Boolean).join(' ')
      // ASTRAL may prepare in a custom folder, even when inventory is limited
      // to managed folders. Only the normal launch path receives this request.
      if (dialog.open && onRescan) {
        body.replaceChildren()
        offerRescan()
      }
    }
  }

  await refresh()
}

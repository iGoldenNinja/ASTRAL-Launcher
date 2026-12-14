import type {Hardware} from './types'

// These are advisory estimates for the bundled ASTRAL build. Never use a model
// name to disable Play, and never infer a working driver from a GPU label.
type Readings = Partial<Hardware> & {
  cpu?: string | null
  cpuV3?: boolean | null
  ramBytes?: number | null
}
type Grade = 'Excellent' | 'Very Good' | 'Good' | 'Fair' | 'Poor' | 'Not compatible' | 'Unknown'
const unknown: Grade = 'Unknown'
const unsupported: Grade = 'Not compatible'
const gib = (bytes?: number | null) =>
  bytes && Number.isFinite(bytes) && bytes > 0 ? Math.max(1, Math.round(bytes / 2 ** 30)) : 0

function graphics(name: string, vram: number, vendorId?: number | null): Grade {
  // Keep this an advisory hardware tier. The Radeon driver path remains experimental.
  if (name === 'Radeon RX 9070 XT') {
    if (vendorId != null && vendorId !== 0x1002) return unknown
    if (!vram) return 'Good'
    if (vram < 6) return 'Poor'
    if (vram < 8) return 'Fair'
    return vram < 12 ? 'Good' : 'Very Good'
  }
  if (/\bGTX\s*(?:[6-9]\d{2}|10\d{2})(?=\b|ti\b)/i.test(name) || /^1070\s*ti$/i.test(name)) return unsupported
  const match = /\bRTX\s*((?:20|30|40|50)(?:50|60|70|80|90))(?=\b|ti\b|super\b)/i.exec(name)
  if (!match) return unknown
  const model = Number(match[1])
  const series = Math.trunc(model / 1000)
  const tier = model % 100
  const portable = /\b(?:laptop|mobile|max-q)\b/i.test(name)
  if ((vram && vram < 6) || model === 2050) return 'Poor'
  if (model === 2060 || model === 3050 || model === 4050 || (vram && vram < 8)) return 'Fair'
  if (tier <= 60 || series === 2 || portable || (vram && vram < 10)) return 'Good'
  if (model === 4090 || model === 5080 || model === 5090) return 'Excellent'
  return 'Very Good'
}

function processor(name: string, supportsV3?: boolean | null): Grade {
  // The runtime CPU-feature check takes precedence over estimated model speed.
  if (supportsV3 === false) return unsupported
  const ryzen = /(?:\bRyzen\s+|^)([3579])\s+(?:PRO\s+)?([12345789])\d{3}(X3D|XT|X|G|GE|F)?\b/i.exec(name)
  if (ryzen) {
    const family = Number(ryzen[1])
    const series = Number(ryzen[2])
    if (series <= 2 || family === 3) return 'Poor'
    if (series <= 4) return family >= 7 ? 'Good' : 'Fair'
    if (family < 7) return 'Good'
    if (series === 9 || (series >= 7 && ryzen[3]?.toUpperCase() === 'X3D')) return 'Excellent'
    return 'Very Good'
  }
  const core = /\bi([3579])[- ](\d{4,5})(?:KF?|F|KS|T|S|U|H|HK|HX|P|G\d)?\b/i.exec(name)
  if (core) {
    const family = Number(core[1])
    const generation = Math.trunc(Number(core[2]) / 1000)
    if (generation < 6) return unsupported
    if (generation > 14) return unknown
    if (generation < 8 || family === 3 || /\d(?:U|P|G\d)\b/i.test(core[0])) return 'Poor'
    if (generation < 10) return 'Fair'
    if (generation < 12 || family < 7) return 'Good'
    return generation >= 13 && family === 9 ? 'Excellent' : 'Very Good'
  }
  return unknown
}

function memory(gb: number): Grade {
  if (!gb) return unknown
  if (gb < 16) return unsupported
  if (gb < 24) return 'Poor'
  if (gb < 32) return 'Fair'
  if (gb < 48) return 'Good'
  if (gb < 64) return 'Very Good'
  return 'Excellent'
}

const normalize = (value?: string | null) =>
  (value ?? '').replace(/\((?:R|TM)\)|[®™]/gi, '').replace(/\s+/g, ' ').trim()

export function assessHardware(info?: Readings | null) {
  const gpu = normalize(info?.gpu)
    .replace(/^(?:AMD )?(?:Radeon )?RX\s*9070\s*XT$/i, 'Radeon RX 9070 XT')
    .replace(/^NVIDIA (?:GeForce )?/i, '').replace(/^AMD Radeon /i, 'Radeon ')
  const cpu = normalize(info?.cpu)
    .replace(/^AMD Ryzen /i, 'Ryzen ')
    .replace(/^\d+(?:st|nd|rd|th) Gen Intel Core /i, 'Intel Core ')
    .replace(/\s+(?:\d+-Core|Eight-Core|Six-Core|Quad-Core|Dual-Core) Processor\b.*$/i, '')
    .replace(/\s+(?:CPU\s+)?@.*$/i, '')
  const ram = gib(info?.ramBytes)
  const vram = gib(info?.vramBytes)
  const grades = [
    {label: 'GPU', model: gpu || 'Graphics card', grade: graphics(gpu, vram, info?.vendorId)},
    {label: 'CPU', model: cpu || 'Processor', grade: processor(cpu, info?.cpuV3)},
    {label: 'RAM', model: ram ? `${ram} GB` : 'System memory', grade: memory(ram)},
  ]
  let note = 'Estimates only. Your driver and graphics settings affect performance.'
  if (info?.cpuV3 === false) note = 'Required x86-64-v3 instructions are unavailable on this system.'
  else if (grades.some(item => item.grade === unsupported)) note = 'One or more parts fall below the ASTRAL target. See details before playing.'
  else if (/\bRadeon\b/i.test(gpu)) note = 'RDNA 2 and newer Radeon cards are experimental. Try FSR with NVIDIA features off.'
  else if (grades.some(item => item.grade === unknown)) note = 'Unknown means the model is missing or unverified. Check the requirements below.'
  else if (grades.some(item => item.grade === 'Poor' || item.grade === 'Fair')) note = 'Try the Series S preset first. Close other apps to free memory.'
  return {grades, note}
}

// Registry and DXGI strings come from outside the webview. Render as text only.
function text(value: string): string {
  return value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

const tones: Record<Grade, string> = {
  'Excellent': 'strong', 'Very Good': 'strong', Good: 'good', Fair: 'fair',
  Poor: 'poor', 'Not compatible': 'poor', Unknown: 'unknown',
}

export function readinessCard(info?: Readings | null): string {
  const {grades, note} = assessHardware(info)
  const rows = grades.map(({label, model, grade}) => `
    <div class="readiness-row">
      <dt>${label}</dt><dd><bdi>${text(model)}</bdi></dd>
      <dd class="readiness-grade" data-tone="${tones[grade]}">${grade}</dd>
    </div>`).join('')
  return `<section class="readiness" aria-label="Hardware estimates">
    <div class="readiness-heading"><h3>Your PC</h3>
      <span><svg aria-hidden="true" viewBox="0 0 20 20"><rect x="3.5" y="8.5" width="13" height="9" rx="2"/><path d="M6 8.5v-3a4 4 0 0 1 8 0v3M10 12v2"/></svg>Checked locally</span>
    </div>
    <dl>${rows}</dl>
    <p>${note}</p>
    <details>
      <summary>How these ratings work</summary>
      <p>ASTRAL estimates suitability from the GPU model, graphics memory, CPU model, CPU features and RAM. These ratings do not block Play or predict FPS. Hardware details stay on this PC.</p>
      <p>Target Windows 10 or 11 x64, x86-64-v3 with AVX2 and at least 16 GB RAM. Use a Direct3D 12 driver with enhanced barriers, Shader Model 6.6, resource binding tier 3 and 32-lane waves. Driver support requires a separate check.</p>
      <p>GeForce RTX is the tested configuration. Radeon RDNA 2 and newer are experimental. Intel graphics remain unverified. Other builds may perform differently.</p>
    </details>
  </section>`
}

// The native read is asynchronous. Replace the estimate only, preserving any
// open explanation and avoiding an unrelated setup or form redraw.
export function refreshReadiness(info: Readings | null): void {
  for (const card of document.querySelectorAll<HTMLElement>('.readiness')) {
    const template = document.createElement('template')
    template.innerHTML = readinessCard(info)
    const fresh = template.content.firstElementChild
    if (!fresh) continue
    const focused = card.querySelector('summary') === document.activeElement
    if (card.querySelector('details[open]')) fresh.querySelector('details')?.setAttribute('open', '')
    card.replaceWith(fresh)
    if (focused) fresh.querySelector('summary')?.focus({preventScroll: true})
  }
}

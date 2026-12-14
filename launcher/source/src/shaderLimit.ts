import { invoke } from '@tauri-apps/api/core'
import './shaderLimit.css'

type Limit = { total: number; cores: number }
type Placement = 'live' | 'preset'

let saved: Limit | undefined
let queued: number | undefined
let pending: number | undefined
let problem = ''
let initialized = false

function view() {
  const total = saved?.total ?? 0
  const cores = queued ?? pending ?? saved?.cores ?? 0
  const value = total ? `${cores} of ${total}` : saved ? 'Unavailable' : 'Checking…'
  const detail = !saved ? 'Checking available physical cores…'
    : !total ? 'This system does not support per-core control.'
    : total === 1 ? 'Only one physical core is available.'
    : 'Use fewer cores to keep other apps responsive during shader preparation.'
  return { total, cores, value, detail, fill: total < 2 ? 0 : Math.round(100 * (cores - 1) / (total - 1)) }
}

export function shaderLimitControl(where: Placement): string {
  const id = 'shader-cpu-' + where
  const { total, cores, value, detail, fill } = view()
  return `<div class="shader-limit shader-limit--${where}" title="${detail}">
    <label for="${id}">
      <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor"
        stroke-width="1.7" stroke-linecap="round" aria-hidden="true">
        <rect x="5" y="5" width="14" height="14" rx="3"/><path d="M9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3"/>
      </svg>Shader CPU cores</label>
    <input id="${id}" type="range" min="1" max="${total || 1}" step="1"
       value="${cores || 1}" data-shader-cores aria-valuetext="${value} physical cores"
       aria-describedby="${id}-help" style="--core-fill:${fill}%" ${total < 2 ? 'disabled' : ''}>
    <span class="shader-count" aria-hidden="true">${value}</span>
    <small id="${id}-help" class="shader-hint">${detail}</small>
    <small role="alert" class="shader-issue" ${problem ? '' : 'hidden'}>${problem}</small>
  </div>`
}

function sync() {
  const { total, cores, value, detail, fill } = view()
  for (const control of document.querySelectorAll<HTMLElement>('.shader-limit')) {
    const slider = control.querySelector<HTMLInputElement>('[data-shader-cores]')!
    slider.disabled = total < 2
    slider.max = String(total || 1)
    slider.value = String(cores || 1)
    slider.setAttribute('aria-valuetext', value + ' physical cores')
    slider.style.setProperty('--core-fill', fill + '%')
    control.title = detail
    control.querySelector('.shader-count')!.textContent = value
    control.querySelector('.shader-hint')!.textContent = detail
    const alert = control.querySelector<HTMLElement>('.shader-issue')!
    alert.textContent = problem
    alert.hidden = !problem
  }
}

// Coalesce thumb movement. Never let an earlier write win over a newer choice.
// Do not rebuild the inputs, which would lose focus mid-drag or mid-keypress.
async function apply(): Promise<void> {
  if (pending !== undefined) return
  while (queued !== undefined) {
    pending = queued
    queued = undefined
    try {
      saved = await invoke<Limit>('shader_cpu_limit', { cores: pending })
      problem = ''
    } catch {
      problem = 'Could not apply or save the core limit. Try again.'
    } finally {
      pending = undefined
      sync()
    }
  }
}

export async function initShaderLimit(): Promise<void> {
  if (initialized) return
  initialized = true
  document.addEventListener('input', event => {
    const slider = event.target
    if (!(slider instanceof HTMLInputElement) || !slider.hasAttribute('data-shader-cores')) return
    if (!saved || slider.disabled) return
    const n = slider.valueAsNumber
    if (!Number.isInteger(n) || n < 1 || n > saved.total) return
    queued = n
    sync()
    void apply()
  })
  try {
    saved = await invoke<Limit>('shader_cpu_limit', { cores: null })
  } catch {
    saved = { total: 0, cores: 0 }
  }
  sync()
}


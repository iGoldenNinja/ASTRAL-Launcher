// Render the values selected by the user, including any effective mode fallback.
export type Overview = {
  preset: string
  resolution: string
  upscaler: string
  mode: string
  frames: string
}

export function overviewValues(o: Overview, label: (raw: string) => string): string[] {
  const up = o.upscaler === 'off' ? 'TAAU'
    : o.upscaler === 'default' ? label('default')
    : o.upscaler === 'dlss' && o.mode === 'native' ? 'DLAA'
    : label(o.upscaler) + ' ' + label(o.mode)
  return [
    o.preset,
    /^\d+x\d+$/.test(o.resolution) ? o.resolution.replace('x', ' × ') : label(o.resolution),
    up,
    label(o.frames === 'default' ? 'off' : o.frames),
  ]
}

export const quickIcons = [
  '<path d="M2 5h8m4 0h8M2 12h3m4 0h13M2 19h12m4 0h4"/><circle cx="12" cy="5" r="2.2"/><circle cx="7" cy="12" r="2.2"/><circle cx="16" cy="19" r="2.2"/>',
  '<rect x="2" y="3.6" width="20" height="13.1" rx=".9"/><path d="M12 17v4m-4 0h8"/>',
  '<path d="m2 7 10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5"/>',
  '<path d="m14.8 1.4-11 12.1h7.1l-1.6 9.1 10.9-12.2h-7.1z"/>',
]
export const dayIcon = '<circle cx="12" cy="12" r="5" fill="currentColor" stroke="none"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19m0-14-1.5 1.5m-11 11L5 19"/>'
export const nightIcon = '<path fill="currentColor" stroke="none" d="M21.9 14.1A10.3 10.3 0 0 1 9.9 2.1a10.1 10.1 0 1 0 12 12Z"/>'
export const moreIcon = '<g fill="currentColor" stroke="none"><circle cx="4" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="20" cy="12" r="1.7"/></g>'

export function strokeIcon(paths:string):string {
  return `<svg aria-hidden="true" viewBox="0 0 24 24" stroke="currentColor" fill="none" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">${paths}</svg>`
}


import { t } from './i18n'

// A feature flag per WebView user profile. Updating a build replaces its
// files, not the profile. Only an actually visible invitation counts.
const marker = 'astral.trainerIntroV1Seen'
export function installTrainerIntro(eligible: () => boolean, open: () => void): void {
  try { if (localStorage.getItem(marker) === '1') return } catch { return }
  let hint: HTMLElement | undefined
  let queued = false
  let displayed = false
  let finished = false
  const observer = new MutationObserver(schedule)
  const events = ['resize', 'focus', 'blur', 'pageshow', 'visibilitychange'] as const

  function remove(): void {
    hint?.remove()
    hint = undefined
  }
  function finish(): void {
    finished = true
    observer.disconnect()
    for (const event of events) window.removeEventListener(event, schedule, true)
    document.removeEventListener('keydown', escape, true)
    remove()
  }
  function seen(): void {
    if (displayed) return
    displayed = true
    try { localStorage.setItem(marker, '1') } catch { /* once this session */ }
  }
  function escape(event: KeyboardEvent): void {
    if (event.key === 'Escape' && hint) {
      event.stopPropagation()
      event.preventDefault()
      seen()
      finish()
    }
  }
  function allowed(button: HTMLElement | null): button is HTMLElement {
    return !!button && eligible() && document.visibilityState === 'visible' && document.hasFocus() &&
      !button.closest('[hidden],[inert]') && button.getBoundingClientRect().width > 0 &&
      !document.querySelector('dialog[open],.h-panel:not([hidden]),#notice:not([hidden]),.palette-drawer[aria-hidden="false"]')
  }
  function position(tab: HTMLElement, tip: HTMLElement): void {
    const b = tab.getBoundingClientRect()
    const scale = tip.getBoundingClientRect().width / tip.offsetWidth || 1
    const middle = (b.left + b.width / 2) / scale
    const left = Math.max(12, Math.min(middle - tip.offsetWidth / 2, window.innerWidth / scale - tip.offsetWidth - 12))
    tip.style.left = left + 'px'
    tip.style.top = (b.bottom / scale + 10) + 'px'
    tip.style.setProperty('--trainer-arrow', (middle - left) + 'px')
  }
  function show(): void {
    queued = false
    if (finished) return
    const button = document.getElementById('tab-Mods')
    if (!allowed(button)) {
      if (displayed) finish()
      else remove()
      return
    }
    if (!hint) {
      const box = document.createElement('aside')
      box.id = 'trainer-intro'
      box.setAttribute('aria-label', 'ASTRAL Trainer')
      const action = document.createElement('button')
      action.type = 'button'
      action.textContent = t('Check out Mods → for our new trainer menu')
      action.onclick = () => { seen(); finish(); open() }
      const dismiss = document.createElement('button')
      dismiss.type = 'button'
      dismiss.textContent = '×'
      dismiss.title = t('Dismiss')
      dismiss.setAttribute('aria-label', t('Dismiss'))
      dismiss.onclick = () => { seen(); finish(); button.focus({preventScroll:true}) }
      box.append(action, dismiss)
      hint = box
      document.body.append(box)
      requestAnimationFrame(() => {
        if (!finished && hint === box && allowed(button) && box.getClientRects().length) seen()
      })
    }
    position(button, hint)
  }
  function schedule(): void {
    if (queued || finished) return
    queued = true
    requestAnimationFrame(show)
  }
  for (const event of events) window.addEventListener(event, schedule, true)
  document.addEventListener('keydown', escape, true)
  observer.observe(document.body, {childList:true, subtree:true, attributes:true,
    attributeFilter:['open','hidden','aria-hidden','aria-selected','inert']})
  schedule()
}

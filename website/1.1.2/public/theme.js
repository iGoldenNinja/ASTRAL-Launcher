(() => {
  const key = 'astral-scheme'
  const root = document.documentElement
  const system = window.matchMedia('(prefers-color-scheme: dark)')
  let choice
  let button
  try {
    const saved = localStorage.getItem(key)
    if (saved === 'dark' || saved === 'light') choice = saved
  } catch { /* Storage is optional. */ }

  function render() {
    root.dataset.scheme = choice || (system.matches ? 'dark' : 'light')
    if (!button) return
    const dark = root.dataset.scheme === 'dark'
    button.setAttribute('aria-checked', String(dark))
    button.title = dark ? 'Switch to day mode' : 'Switch to night mode'
  }

  render()
  document.addEventListener('DOMContentLoaded', () => {
    button = document.getElementById('theme')
    button.addEventListener('click', () => {
      choice = root.dataset.scheme === 'dark' ? 'light' : 'dark'
      render()
      try { localStorage.setItem(key, choice) } catch { /* Use the current page only. */ }
    })
    render()
    button.hidden = false
    system.addEventListener('change', render)
  })
})()

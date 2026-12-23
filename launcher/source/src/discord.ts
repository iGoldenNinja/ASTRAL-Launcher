import {invoke} from '@tauri-apps/api/core'
import './discord.css'

const messages = {
  off: 'Activity sharing is off',
  ready: 'Ready for your next game',
  waiting: 'Waiting for Discord desktop',
  connected: 'Discord confirmed the title and logo',
  partial: 'Discord may show a different title or logo',
}
type Activity = {enabled:boolean; status:keyof typeof messages}
let enabled = false

export function discordButton():string {
  return `<button type="button" id="h-discord" data-action="open-discord" aria-label="Discord activity" title="Discord activity" aria-haspopup="dialog" data-enabled="${enabled}">
    <img src="/discord.svg" width="23" height="17" alt="">
  </button>`
}

function indicate(info:Activity) {
  enabled = info.enabled
  const button = document.getElementById('h-discord')
  if (button) {
    button.dataset.enabled = String(enabled)
    button.title = enabled ? 'Discord activity enabled' : 'Discord activity'
  }
}

export function prepareDiscord() {
  void invoke<Activity>('discord_presence').then(indicate).catch(()=>{})
}

export function openDiscord() {
  if (document.getElementById('discord-dialog')) return
  const dialog = document.createElement('dialog')
  dialog.id = 'discord-dialog'
  dialog.setAttribute('aria-labelledby','discord-heading')
  dialog.innerHTML = `
    <header>
      <img src="/discord.svg" width="27" height="20" alt="">
      <h2 id="discord-heading">Discord activity</h2>
      <button type="button" class="h-x" aria-label="Close">×</button>
    </header>
    <section aria-label="Activity preview">
      <img src="/gta_vi.png" alt="GTA VI" width="70" height="72">
      <div><small>PLAYING</small><strong>ASTRAL · Grand Theft Auto VI</strong>
        <span role="status" aria-live="polite">Checking status…</span>
      </div>
    </section>
    <div class="discord-control">
      <label for="discord-toggle">Show gameplay on Discord</label>
      <button type="button" id="discord-toggle" class="lib-toggle" role="switch" aria-label="Show gameplay on Discord" aria-checked="false" disabled></button>
    </div>
    <p>Shares the title, logo and elapsed time only while playing a game launched here. Discord desktop must be open. Your activity privacy settings still apply.</p>`
  document.body.append(dialog)
  const toggle = dialog.querySelector<HTMLButtonElement>('#discord-toggle')!
  const status = dialog.querySelector<HTMLElement>('[role=status]')!
  let saving = false
  let failed = false
  let revision = 0
  async function sync(set?:boolean) {
    const current = ++revision
    if (set !== undefined) {
      saving = true
      toggle.disabled = true
    }
    try {
      const info = set === undefined ? await invoke<Activity>('discord_presence') :
        await invoke<Activity>('set_discord_presence',{enabled:set})
      if (current !== revision) return
      if (dialog.isConnected || set !== undefined) indicate(info)
      toggle.setAttribute('aria-checked',String(info.enabled))
      toggle.disabled = false
      if (set !== undefined) failed = false
      if (!failed && status.textContent !== messages[info.status]) status.textContent = messages[info.status]
    } catch {
      if (current !== revision) return
      if (set !== undefined) failed = true
      status.textContent = failed ? 'Couldn’t save. Check folder permissions and retry.' : 'Status unavailable'
      toggle.disabled = set === undefined
    } finally {
      if (current === revision) saving = false
    }
  }
  const timer = window.setInterval(()=>{ if (!saving) void sync() },1500)
  dialog.addEventListener('close',()=>{ window.clearInterval(timer); dialog.remove() },{once:true})
  dialog.querySelector('header button')!.addEventListener('click',()=>dialog.close())
  toggle.addEventListener('click',()=>void sync(toggle.getAttribute('aria-checked') !== 'true'))
  dialog.showModal()
  void sync()
}

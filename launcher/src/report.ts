import { backendText } from './backend-text'
import { copyDiagnostics } from './api/diagnostics'
import { icons } from './controls'
import { setNotice } from './feedback'
import { t } from './i18n'
import { formatBytes, tx } from './render'
import { state } from './state'
import { esc } from './ui'
import { invoke } from '@tauri-apps/api/core'
import { save } from '@tauri-apps/plugin-dialog'

export interface ReportFile { name: string, text: string }

const about: Record<string, string> = {
  'report.txt': 'Your PC, versions, settings and the last errors, in short',
  'launcher-log.txt': 'What the launcher and the game wrote during the last runs',
  'game-crashes.txt': 'What the game wrote when it stopped',
}

export function reportFiles(files: ReportFile[]): string {
  return files.map(file => `<details>
    <summary><b><bdi dir="ltr">${esc(file.name)}</bdi></b> · ${formatBytes(new TextEncoder().encode(file.text).length)}
      <small>${tx(about[file.name] ?? '')}</small></summary>
    <pre tabindex="0" dir="ltr">${esc(file.text)}</pre>
  </details>`).join('')
}

/** Shows every file of the report as it will be written. Nothing is written or sent before the player saves it. */
export async function makeReport(): Promise<void> {
  if (document.querySelector('dialog.version-picker')) return
  const dialog = document.createElement('dialog')
  dialog.className = 'version-picker report'
  dialog.setAttribute('aria-labelledby', 'report-title')
  dialog.innerHTML = `
    <h2 id="report-title">${tx('Make a report')}</h2>
    <p>${tx('A .zip file to attach when you ask for help. Names, folders, addresses and serial numbers are blanked out. Open a file below to see exactly what is in it. Nothing is sent.')}</p>
    <div class="report-files"></div>
    <p role="status">${tx('Collecting…')}</p>
    <div class="version-actions">
      <button class="btn" type="button" autofocus>${tx('Cancel')}</button>
      <button class="btn" type="button" disabled>${tx('Copy the short version')}</button>
      <button class="btn primary" type="button" disabled>${tx('Save…')}</button>
    </div>`
  const status = dialog.querySelector<HTMLElement>('[role=status]')!
  const [cancel, copy, write] = dialog.querySelectorAll<HTMLButtonElement>('.version-actions button')
  const attempt = async (work: () => Promise<void>) => {
    write.disabled = copy.disabled = true
    try { await work() } catch (error) { status.textContent = backendText(String(error)) }
    write.disabled = copy.disabled = false
  }
  cancel.onclick = () => dialog.close()
  dialog.onclose = () => dialog.remove()
  document.querySelector('#app')!.append(dialog)
  dialog.showModal()
  copy.onclick = () => attempt(async () => {
    await copyDiagnostics(state.config)
    status.textContent = t('Copied. You can paste it in a message.')
  })
  write.onclick = () => attempt(async () => {
    const path = await save({
      title: t('Make a report'), defaultPath: 'viceh-report.zip', filters: [{ name: t('Report'), extensions: ['zip'] }],
    })
    if (!path) return
    await invoke<void>('save_report', { path: /\.zip$/i.test(path) ? path : path + '.zip' })
    dialog.close()
    setNotice(t('Report saved. Attach the file where you ask for help.'))
  })
  try {
    const files = await invoke<ReportFile[]>('prepare_report', { config: state.config })
    if (!dialog.open) return
    dialog.querySelector('.report-files')!.innerHTML = reportFiles(files)
    status.textContent = ''
    write.disabled = copy.disabled = false
  } catch (error) {
    status.textContent = backendText(String(error))
  }
}

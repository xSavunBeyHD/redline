// vodka-rdna's rows of the Mods page: script hooks and removing mod files.
// Pure renderers; src/rdna.ts holds their actions.
import { icons } from './controls'
import { t } from './i18n'
import type { ScriptHookEntry } from './types'
import { esc } from './ui'

const tx = (source: string, ...args: (string | number)[]) => esc(t(source, ...args))

/** The script hooks section of the Mods page. */
export function renderScriptHooks(hooks: ScriptHookEntry[] | undefined, busy: boolean): string {
  const list = hooks ?? []
  const disabled = busy ? ' disabled' : ''
  const rows = list.map(hook => `<div class="mod-row script-hook" title="${esc(hook.path)}">
      <span><bdi>${esc(hook.name)}</bdi><small dir="ltr">${esc(hook.exists ? hook.folder : t('File not found'))}</small></span>
      <span class="mod-buttons">
        <button type="button" class="btn sm ghost" data-open-folder="${esc(hook.folder)}"${hook.exists ? '' : ' disabled'}>${icons.folder}<span>${tx('Open folder')}</span></button>
        <button type="button" class="btn sm ghost" data-hook-remove="${esc(hook.path)}" aria-label="${tx('Remove {0}', hook.name)}"${disabled}>${icons.trash}</button>
        <label class="switch-label"><input type="checkbox" data-hook-toggle="${esc(hook.path)}"${hook.enabled ? ' checked' : ''}${disabled || !hook.exists ? ' disabled' : ''} aria-label="${esc(hook.name)}"></label>
      </span>
    </div>`).join('')
  return `<section class="mod-group script-hooks">
    <div class="mod-folder">
      <div><strong>${tx('Script hooks')}</strong>
        <p>${tx('DLLs loaded from their own folders (LARP_SCRIPT_HOOKS), so files beside them load too.')}</p></div>
      <button type="button" class="btn" data-action="add-script-hook"${disabled}>${icons.upload}<span>${tx('Add script hook')}</span></button>
    </div>
    ${rows || `<p class="mod-note">${tx('No script hooks added.')}</p>`}
  </section>`
}

export interface TrueKeysStatus {
  version: string
  page: string
  gameDirReady: boolean
  cached: boolean
  installed: boolean
  hostPadKept: boolean
  cacheDir: string
}

/** Optional TrueKeys (native keyboard & mouse) section on the Mods page. */
export function renderTrueKeys(status: TrueKeysStatus | undefined, busy: boolean): string {
  const version = status?.version ?? '0.4.4'
  const installed = status?.installed ?? false
  const gameReady = status?.gameDirReady ?? false
  const disabled = busy || !gameReady
  const stateLabel = installed
    ? status?.hostPadKept
      ? t('Installed · host_pad = keep')
      : t('Installed')
    : !gameReady
      ? t('Set your game folder in Settings first.')
      : status?.cached
        ? t('Ready to install (cached)')
        : t('Not installed (downloaded on demand)')
  return `<section class="mod-group truekeys-card">
    <div class="mod-folder">
      <div><strong>${tx('TrueKeys (Native Keyboard & Mouse)')}</strong>
        <p>${tx('Optional v{0} (GPL-3.0). Downloaded from GitHub and verified via SHA-256 — never bundled. Sets host_pad = keep and auto-enables LARP_MOUSE_RAW_THREAD=0.', version)}</p>
        <small>${esc(stateLabel)}</small></div>
      <div class="mod-buttons">
        ${installed
          ? `<button type="button" class="btn ghost" id="truekeys-uninstall" data-action="truekeys-uninstall"${disabled ? ' disabled' : ''}>${icons.trash}<span>${tx('Uninstall')}</span></button>`
          : ''}
        <button type="button" class="btn${installed ? '' : ' primary'}" id="truekeys-install" data-action="truekeys-install"${disabled ? ' disabled' : ''}>${icons.upload}<span>${tx(installed ? 'Reinstall' : 'Install TrueKeys')}</span></button>
      </div>
    </div>
  </section>`
}

/** Remove buttons beside the mod files the page lists. */
export function renderModRemove(path: string, name: string, busy: boolean): string {
  return `<button type="button" class="btn sm ghost mod-remove" data-mod-remove="${esc(path)}"
    aria-label="${tx('Remove {0}', name)}" title="${tx('Remove {0}', name)}"${busy ? ' disabled' : ''}>${icons.trash}</button>`
}


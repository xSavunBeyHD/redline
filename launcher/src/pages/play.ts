import { backendText } from '../backend-text'
import { defaultUpscalerMode, icons, outputSize } from '../controls'
import { updateFrameMetrics } from '../frameMetrics'
import { activeConsoleProfile, graphicsPresets, matchesPreset } from '../graphics-presets'
import { getLanguage, listSeparator, t } from '../i18n'
import { currentFit, renderFitBar } from '../vram-fit'
import {
  compactGpuName,
  displayChoice,
  el,
  formatBytes,
  formatDuration,
  formatChoiceLabel,
  isNvidiaGpu,
  replaceContent,
  selectedRuntimes,
  settingValue,
  tx,
} from '../render'
import { playWhenDone, shadersReady } from '../preparation'
import { ShaderStats } from '../shaderStats'
import { state } from '../state'
import { type LogLine, type ProcessKind } from '../types'
import { esc } from '../ui'
import { type Page, views } from '../views'
import { consoleField } from './settings/presets'
import { firstRunPlayHint, firstRunReady, firstRunSubtitle, renderFirstRunSetup, showFirstRun, updateFirstRunActions } from './first-run'

function resetLiveMetrics(kind: ProcessKind): void {
  state.telemetry = { startedAt: Date.now(), fps: null, frameMs: null }
  if (kind === 'play') state.shaderResult = undefined
  if (kind === 'shaders') {
    state.shaderStats = new ShaderStats()
    state.shaderResult = undefined
  }
}

function ingestLogMetrics(line: LogLine): void {
  const text = line.text
  if (state.process?.active && state.process.kind === 'play') {
    updateFrameMetrics(state.telemetry, text)
  }
  if (state.process?.active && state.process.kind === 'shaders' && state.shaderStats.ingest(text)) updateShaderDrawer()
}

function updateShaderDrawer(): void {
  const result = el('shader-result')
  const summary = el('shader-result-text')
  if (result && summary) {
    result.hidden = !state.shaderResult || !!state.process?.active || (state.firstRunPending && state.shaderResult.interrupted)
    if (state.shaderResult) summary.textContent = state.shaderStats.summary(state.shaderResult.interrupted, t, getLanguage())
  }
  const drawer = el('shader-drawer')
  const show = !!state.process?.active && state.process.kind === 'shaders'
  if (drawer) drawer.hidden = !show
  const limitEl = el('shader-compile-limit')
  if (limitEl) {
    const limit = show ? state.shaderStats.compileLimit : null
    const notice = !limit ? '' : limit.reason === 'commit'
      ? state.boot?.platform?.requiredChecks.includes('setup')
        ? t('Memory is low. Worker limit reduced to {0}.', limit.workers)
        : t('Windows is near its commit limit. Worker limit reduced to {0}.', limit.workers)
      : t('Available RAM is low. Worker limit reduced to {0}.', limit.workers)
    limitEl.hidden = !notice
    if (limitEl.textContent !== notice) limitEl.textContent = notice
  }
  if (!show || !state.process) return

  const msgEl = el('shader-msg')
  const pctEl = el('shader-pct')
  const track = el('shader-track')
  const fill = el('shader-fill')
  const cTrans = el('shader-c-translated')
  const cCached = el('shader-c-cached')
  const cPipes = el('shader-c-pipelines')
  const cElapsed = el('shader-c-elapsed')

  const label = el('shader-counter-label')
  if (label) label.textContent = t(state.shaderStats.label)
  const shaderDone = state.process.done ?? state.shaderStats.done
  const shaderTotal = state.process.total ?? state.shaderStats.total
  // After the shaders, this core prepares the recorded pipelines.
  const replay = state.shaderStats.pipelineProgress
  const pipeline = replay && replay.total > 0 && shaderDone != null && shaderTotal != null && shaderDone >= shaderTotal ? replay : null
  const done = pipeline?.done ?? shaderDone
  const total = pipeline?.total ?? shaderTotal
  const hasDeterminate = done != null && total != null && total > 0
  const pct = hasDeterminate ? Math.min(100, Math.round((Math.min(done, total) / total) * 100)) : null

  if (msgEl) {
    if (hasDeterminate) {
      msgEl.textContent = pipeline ? (done >= total ? t('Finalizing pipeline cache') : t('Preparing pipelines'))
        : state.shaderStats.compatibility ? t('Translating shaders in compatibility mode')
        : done >= total ? t('Finishing…') : t('Preparing shaders')
    } else if (!state.process.message || /^preparing shaders$/i.test(state.process.message.trim()) || /^starting/i.test(state.process.message.trim())) {
      msgEl.textContent = state.firstRunPending ? t('Scanning game shader archives…') : t('Scanning game shader archives (~1–2 min on first pass)…')
    } else {
      msgEl.textContent = backendText(state.process.message)
    }
  }

  if (pctEl) pctEl.textContent = pct != null ? `${pct}%` : '…'
  const eta = el('shader-eta')
  if (eta) {
    const elapsed = state.telemetry.startedAt ? Date.now() - state.telemetry.startedAt : 0
    eta.textContent = hasDeterminate && done > 0 && done < total && elapsed > 0
      ? t('About {0} left', formatDuration(Math.ceil(elapsed * (total - done) / done / 1000) * 1000))
      : hasDeterminate && done >= total ? t('Finishing…') : t('Estimating…')
  }
  if (track && fill) {
    if (pct == null) track.removeAttribute('aria-valuenow')
    else track.setAttribute('aria-valuenow', String(pct))
    track.classList.toggle('indeterminate', !hasDeterminate)
    fill.style.width = pct != null ? `${pct}%` : '34%'
  }

  if (cTrans) {
    cTrans.textContent =
      shaderDone != null && shaderTotal != null ? t('{0} / {1}', shaderDone.toLocaleString(getLanguage()), shaderTotal.toLocaleString(getLanguage())) : shaderDone != null ? shaderDone.toLocaleString(getLanguage()) : '—'
  }
  if (cCached) cCached.textContent = state.shaderStats.cached != null ? state.shaderStats.cached.toLocaleString(getLanguage()) : '—'
  if (cPipes) cPipes.textContent = replay?.total
    ? t('{0} / {1}', replay.done.toLocaleString(getLanguage()), replay.total.toLocaleString(getLanguage()))
    : state.shaderStats.pipelines != null ? state.shaderStats.pipelines.toLocaleString(getLanguage()) : '—'
  if (cElapsed) {
    cElapsed.textContent = state.telemetry.startedAt ? formatDuration(Date.now() - state.telemetry.startedAt) : '00:00'
  }
}

function isPlaying(): boolean {
  return !!state.process?.active && state.process.kind === 'play'
}

function playHeading(): [string, string] {
  if (isPlaying()) return [t('Playing'), t('Changes here apply the next time you start the game. Press F10 in game to change settings now.')]
  if (showFirstRun()) return [t('Set up Redline'), firstRunSubtitle()]
  if (state.process?.active && state.process.kind === 'shaders') {
    return [t('Preparing shaders'), playWhenDone()
      ? t('The game starts when preparation finishes.')
      : t('You can change settings while shaders are prepared.')]
  }
  if (state.process?.crash) {
    return [t('The game closed unexpectedly'), '']
  }
  const gpu = compactGpuName(state.hardware?.gpu)
  const vram = state.hardware?.vramBytes
  // vodka-rdna: the CPU and its compute class, which size the compile workers.
  const cpu = state.hardware?.cpu
  const cpuPart = cpu?.name ? ` · ${cpu.name} · ${t('Compute {0}', cpu.compute.toFixed(1))}` : ''
  return [firstRunReady() ? t('Ready to play') : firstRunPlayHint(), (vram ? t('{0} · {1} VRAM', gpu, formatBytes(vram)) : gpu) + cpuPart]
}

function renderFactsBarInner(): string {
  const { recommended, pending, verified } = selectedRuntimes()
  const checked = state.runtimesChecked && !!recommended.length
  const gameProblem = state.setupChecks.some(check => check.id === 'gamefiles' && check.status === 'bad')
  const preparing = state.process?.active && state.process.kind === 'shaders'
  const ready = shadersReady()
  const fact = (id: string, status: 'ok' | 'warn' | 'idle', label: string, detail: string, action: string, button: string): string => `
    <div class="fact-item ${status}" id="fact-${id}">
      <span class="fact-mark" aria-hidden="true">${status === 'ok' ? icons.check : status === 'warn' ? icons.warn : icons.clock}</span>
      <div><h3>${esc(label)}</h3><p><bdi>${esc(detail)}</bdi></p></div>
      <button type="button" class="btn sm${id === 'shaders' && !ready ? '' : ' ghost'}" id="fact-action-${id}" ${action}
        aria-label="${esc(label)} · ${esc(button)}">${esc(button)}</button>
    </div>`
  return [
    fact('shaders', ready ? 'ok' : 'idle', t('Shaders'),
      preparing ? t('Preparing shaders') : ready ? t('Shaders ready') : t('Not checked'),
      preparing || ready ? 'data-tab="Logs"' : 'data-process="shaders"', preparing || ready ? t('Logs') : t('Prepare shaders')),
    fact('game', gameProblem ? 'warn' : 'ok', t('Game folder'), state.config.paths.gameDir,
      'data-jump-settings="launcher" data-focus-path="gameDir"', t('Change')),
    fact('runtimes', !checked ? 'idle' : pending.length ? 'warn' : 'ok', t('Runtimes'),
      checked ? t('{0}/{1} Verified', verified, recommended.length) : t('Not checked'), 'data-tab="Runtimes"', t('Show')),
  ].join('')
}

const lastFacts = new WeakMap<HTMLElement, string>()

function updateFactsBar(): void {
  const bar = el('play-facts')
  if (!bar) return
  bar.hidden = state.tab !== 'System' || state.subTab !== 'Health'
  if (bar.hidden) return
  el('health-title')!.textContent = playHeading()[0]
  el('health-note')!.textContent = shadersReady() ? '' : t('Preparing shaders first reduces stutter in new areas.')
  const html = renderFactsBarInner()
  if (lastFacts.get(bar) !== html) {
    replaceContent(bar, html)
    lastFacts.set(bar, html)
  }
}

export function graphicsSummary(): string {
  const profile = activeConsoleProfile()
  const up = settingValue('upscaler')
  const provider = up === 'default' ? (isNvidiaGpu() ? 'dlss' : 'fsr') : up
  const mode = displayChoice('upscaler_mode')
  return [
    t(consoleField.choices!.find(([id]) => id === profile)![1]),
    provider === 'off' ? 'TAAU' :
      formatChoiceLabel(provider) + ' ' + formatChoiceLabel(mode === 'default' ? defaultUpscalerMode(state.config.launch.console) : mode),
    formatChoiceLabel(outputSize(state.config.launch.console, state.config.launch.resolution, state.hardware, state.config.launch.ultrawide)),
  ].join(listSeparator())
}

function updateQuickGraphics(): void {
  if (state.tab === 'Settings') views.drawSettingsTabContent()
  else if (state.tab === 'Play' && !showFirstRun()) views.renderPane()
  views.updateChrome()
}

export function launchNotices(): string {
  return `
      <div id="driver-block"></div>
      <section id="crash-card" tabindex="-1" aria-labelledby="crash-title" hidden></section>
      <div class="update-banner" id="update-banner" role="region" aria-label="${tx('Redline update')}" hidden></div>
      <div class="callout" id="shader-result" hidden>
        <p class="callout-text" id="shader-result-text" role="status"></p>
        <button type="button" class="btn sm ghost" data-action="dismiss-shader-result">${tx('Dismiss')}</button>
      </div>
      <div class="shader-drawer" id="shader-drawer" aria-label="${tx('Shader preparation')}" hidden>
        <div class="shader-drawer-top">
          <div class="shader-drawer-title">
            <span class="shader-drawer-msg" id="shader-msg">${tx('Starting…')}</span>
          </div>
        </div>
        <p class="callout-text" id="shader-compile-limit" role="status" hidden></p>
        <dl class="shader-counters">
          <div class="shader-counter"><dt id="shader-counter-label">${tx('Processed')}</dt><dd id="shader-c-translated">—</dd></div>
          <div class="shader-counter"><dt>${tx('Cached')}</dt><dd id="shader-c-cached">—</dd></div>
          <div class="shader-counter"><dt>${tx('Pipelines')}</dt><dd id="shader-c-pipelines">—</dd></div>
          <div class="shader-counter"><dt>${tx('Elapsed')}</dt><dd id="shader-c-elapsed">00:00</dd></div>
        </dl>
      </div>

      `
}

function engineBadges(): { label: string; value: string; tone: 'ok' | 'muted' | 'hot' }[] {
  const hw = state.hardware
  const rdna2 = hw?.arch === 'rdna2'
  const tight = rdna2 && (hw?.vramBytes ?? 0) > 0 && (hw?.vramBytes ?? 0) < 10 * 1024 ** 3
  const env = state.config.launch.customEnv ?? {}
  const tiledVal = env.LARP_ALIAS_TILED_AMD?.trim().toLowerCase()
  const tiledOn = tiledVal ? ['1', 'on', 'true', 'yes'].includes(tiledVal) : rdna2
  const overlapVal = env.LARP_ALIAS_OVERLAP_LIMIT?.trim().toLowerCase()
  const overlapOff = overlapVal ? ['0', 'off', 'false', 'no'].includes(overlapVal) : tight
  const f16Val = env.LARP_F16_ALU?.trim().toLowerCase()
  const f16On = f16Val ? ['1', 'on', 'true', 'yes'].includes(f16Val) : false
  return [
    { label: t('Tiled Alias'), value: tiledOn ? t('On') : t('Off'), tone: tiledOn ? 'ok' : 'muted' },
    { label: t('Overlap Limit'), value: overlapOff ? t('Off') : t('On'), tone: overlapOff ? 'ok' : 'muted' },
    { label: t('RT Build Cap'), value: rdna2 ? '4' : t('Auto'), tone: rdna2 ? 'ok' : 'muted' },
    { label: t('Desc Yield'), value: env.LARP_DESC_READ_YIELD === '0' ? t('Off') : t('On'), tone: env.LARP_DESC_READ_YIELD === '0' ? 'muted' : 'ok' },
    { label: t('Smart Trim'), value: tight ? t('Auto') : t('Default'), tone: tight ? 'ok' : 'muted' },
    { label: t('F16 ALU'), value: f16On ? t('On') : t('Off'), tone: f16On ? 'hot' : 'muted' },
  ]
}

function renderPlayDashboard(): string {
  const hw = state.hardware
  const gpu = compactGpuName(hw?.gpu)
  const vram = hw?.vramBytes ? formatBytes(hw.vramBytes) : '—'
  const ram = hw?.ramBytes ? formatBytes(hw.ramBytes) : '—'
  const driver = hw?.amdDriver || hw?.driverVersion || '—'
  const cpu = hw?.cpu?.name ? `${hw.cpu.name} (${t('Compute {0}', hw.cpu.compute.toFixed(1))})` : hw ? t('{0} threads', hw.logicalCores) : t('Detecting…')
  const archTag = hw?.arch && hw.arch !== 'unknown' ? hw.arch.toUpperCase() : 'GPU'
  const fit = currentFit()
  const presets = graphicsPresets()
  const current = presets.find(matchesPreset)
  const ready = firstRunReady()
  const shaderReady = shadersReady()
  const { recommended, pending, verified } = selectedRuntimes()
  const rtLabel = state.runtimesChecked && recommended.length ? `${verified}/${recommended.length}` : '—'
  const badges = engineBadges()
  const summary = graphicsSummary()

  return `<div class="rl-home">
    <section class="rl-hero">
      <div class="rl-hero-main">
        <div class="rl-hero-kicker">
          <span class="rl-pill rl-pill-${ready ? 'ok' : 'warn'}"><span class="rl-dot"></span>${esc(ready ? t('Ready to play') : firstRunPlayHint())}</span>
          <span class="rl-pill rl-pill-arch">${esc(archTag)}</span>
          <span class="rl-pill rl-pill-muted">v0.1.3</span>
        </div>
        <h1 class="rl-hero-title">${esc(gpu)}</h1>
        <p class="rl-hero-sub">${esc(summary)}</p>
        <div class="rl-spec-grid">
          <div class="rl-spec"><span>VRAM</span><strong>${esc(vram)}</strong></div>
          <div class="rl-spec"><span>RAM</span><strong>${esc(ram)}</strong></div>
          <div class="rl-spec"><span>${tx('Driver')}</span><strong>${esc(driver)}</strong></div>
          <div class="rl-spec"><span>CPU</span><strong>${esc(cpu)}</strong></div>
        </div>
      </div>
      <div class="rl-hero-side">
        ${fit.budget_gb ? renderFitBar(fit, false) : `<div class="rl-vram-empty"><span>${tx('VRAM estimate')}</span><strong>${esc(vram)}</strong><small>${esc(t('Waiting for hardware probe…'))}</small></div>`}
        <div class="rl-status-chips">
          <button type="button" class="rl-mini-stat ${shaderReady ? 'ok' : ''}" data-process="shaders">
            <span>${tx('Shaders')}</span>
            <strong>${esc(shaderReady ? t('Ready') : t('Prepare'))}</strong>
          </button>
          <button type="button" class="rl-mini-stat ${pending.length ? 'warn' : 'ok'}" data-tab="Runtimes">
            <span>${tx('Runtimes')}</span>
            <strong>${esc(rtLabel)}</strong>
          </button>
        </div>
      </div>
    </section>

    <section class="rl-section">
      <div class="rl-section-head">
        <h2>${tx('Quick Presets')}</h2>
        <button type="button" class="btn sm ghost" data-jump-settings="graphics">${tx('Open Graphics')} ${icons.arrowRight}</button>
      </div>
      <div class="rl-preset-grid" role="radiogroup" aria-label="${tx('Quality preset')}">
        ${presets.map((item, idx) => {
          const active = item === current
          const dotColor = active ? 'var(--rl-stripe)' : idx === 0 ? '#34d399' : idx === 1 ? '#60a5fa' : idx === 2 ? '#fbbf24' : '#e11d48'
          return `<button type="button" class="look rl-preset-card" role="radio" id="play-preset-${item.id}"
            data-action="graphics-preset" data-profile="${item.id}" aria-checked="${active}"${state.hardwarePending || !state.settingsLoaded ? ' disabled' : ''}>
            <span class="rl-preset-head">
              <span class="rl-preset-dot" style="background:${dotColor}" aria-hidden="true"></span>
              <span class="rl-preset-name">${tx(item.label)}</span>
            </span>
            <span class="rl-preset-meta">${esc(formatChoiceLabel(item.mode))} · ${esc(item.draw)} · ${esc(item.settings.texture_detail === 'full' ? t('Full tex') : t('−1 tex'))}</span>
          </button>`
        }).join('')}
      </div>
    </section>

    <section class="rl-section">
      <div class="rl-section-head">
        <h2>${tx('Active Redline Engine Tuning')}</h2>
        <button type="button" class="btn sm ghost" data-jump-settings="advanced">${tx('Advanced')} ${icons.arrowRight}</button>
      </div>
      <div class="rl-engine-badges">
        ${badges.map(b => `<div class="rl-engine-badge tone-${b.tone}"><span>${esc(b.label)}</span><strong>${esc(b.value)}</strong></div>`).join('')}
      </div>
    </section>

    <section class="rl-section rl-shortcuts">
      <button type="button" class="rl-jump-card" data-jump-settings="display">
        <span class="rl-jump-icon">${icons.settings}</span>
        <div><strong>${tx('Display & Input')}</strong><small>${tx('Resolution, FPS cap, HDR, controls & folders')}</small></div>
      </button>
      <button type="button" class="rl-jump-card" data-tab="Mods">
        <span class="rl-jump-icon">${icons.mods}</span>
        <div><strong>${tx('Mods')}</strong><small>${tx('Native toggles, Script Hooks & folder access')}</small></div>
      </button>
      <button type="button" class="rl-jump-card" data-tab="Saves">
        <span class="rl-jump-icon">${icons.folder}</span>
        <div><strong>${tx('Saves')}</strong><small>${tx('Backups, restore & import from other installs')}</small></div>
      </button>
      <button type="button" class="rl-jump-card" data-tab="Logs">
        <span class="rl-jump-icon">${icons.console}</span>
        <div><strong>${tx('System & Logs')}</strong><small>${tx('Health checks, runtimes & live console')}</small></div>
      </button>
    </section>
  </div>`
}

function renderPlay(): string {
  return showFirstRun() ? renderFirstRunSetup() : renderPlayDashboard()
}

function updatePlay(): void {
  if (showFirstRun()) updateFirstRunActions()
}

const playPage: Page = {
  render: renderPlay, restoreFocus: true, update: updatePlay,
}

export {
  ingestLogMetrics,
  playPage,
  resetLiveMetrics,
  updateFactsBar,
  playHeading,
  updateQuickGraphics,
  updateShaderDrawer,
}

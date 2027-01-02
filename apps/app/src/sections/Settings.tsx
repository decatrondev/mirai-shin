import { useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { CheckField, Segmented } from '@mirai-shin/ui'
import { LANGS, type Lang } from '@mirai-shin/i18n'
import { Trouble, usePlayback } from '../panel/Fields'
import { useSetting } from '../panel/useSetting'
import { saveTheme, savedTheme, type Language, type Theme } from '../prefs'
import { useStore } from '../store'
import { codeText } from '../text'
import type { General } from '../types'

type Props = { language: Language; choose: (l: Language) => void; onWelcome: () => void }

export function Settings({ language, choose, onWelcome }: Props) {
  const { t } = useTranslation()
  const { daemon, status } = useStore()
  const [theme, setTheme] = useState<Theme>(savedTheme)
  const on = daemon.state === 'on'
  const general = on ? status.data?.settings : undefined

  return (
    <>
      <Group title={t('settings.look')}>
        <Segmented
          label={t('settings.theme')} value={theme} onChange={v => { setTheme(v); saveTheme(v) }}
          options={[{ value: 'dark', label: t('settings.dark') }, { value: 'light', label: t('settings.light') }, { value: 'system', label: t('settings.system') }]}
        />
        <Segmented
          label={t('settings.language')} value={language} onChange={choose}
          options={[{ value: 'system', label: t('settings.system') }, ...(Object.keys(LANGS) as Lang[]).map(l => ({ value: l, label: LANGS[l] }))]}
        />
      </Group>
      {general && (
        <>
          <Startup general={general} />
          {general.tray && <Tray tray={general.tray} />}
          <Folder general={general} />
          <Videos />
          <Log general={general} />
        </>
      )}
      {/* Sin servicio no hay qué cambiar: se dice en vez de esconderlo. */}
      {!on && daemon.state !== 'connecting' && <p className="note" role="status">{t('settings.needsService')}</p>}
      {on && status.data && !general && <p className="note" role="status">{codeText(t, 'error', 'unknown_method')}</p>}
      <Service onWelcome={onWelcome} />
    </>
  )
}

function Group({ title, text, children }: { title: string; text?: string; children: ReactNode }) {
  return (
    <section className="group">
      <h2>{title}</h2>
      {text && <p className="muted">{text}</p>}
      {children}
    </section>
  )
}

/** Un pedido suelto: mientras va, su botón queda ocupado; si falla, se dice por qué. */
function useAction() {
  const { backend } = useStore()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const [notSaved, setNotSaved] = useState(false)
  const run = async (method: string, params?: unknown) => {
    if (busy) return false
    setBusy(true)
    setError(undefined)
    try {
      setNotSaved(!!(await backend.call<{ not_saved?: boolean } | null>(method, params))?.not_saved)
      return true
    } catch (e) {
      setError(String(e))
      return false
    } finally {
      setBusy(false)
    }
  }
  return { busy, error, notSaved, run }
}

export function Startup({ general: { autostart }, text }: { general: General; text?: string }) {
  const { t } = useTranslation()
  const { busy, error, run } = useAction()
  const { state, problem, command } = autostart
  return (
    <Group title={t('settings.startup')} text={text ?? t('settings.startupText')}>
      {state !== 'unavailable' && (
        <CheckField
          label={t('settings.autostart')} checked={state === 'on'}
          hint={state === 'asking' ? t('settings.autostartAsking') : undefined}
          onChange={on => { if (!busy) void run('autostart.set', { on }) }}
        />
      )}
      {problem && (
        <div className="settings-note" role="status">
          <p>{codeText(t, 'error', problem)}</p>
          {command && <code className="wrap">{command}</code>}
        </div>
      )}
      <Trouble error={error} notSaved={false} />
    </Group>
  )
}

function Tray({ tray: { on, problem } }: { tray: NonNullable<General['tray']> }) {
  const { t } = useTranslation()
  const { busy, error, notSaved, run } = useAction()
  return (
    <Group title={t('settings.tray')} text={t('settings.trayText')}>
      <CheckField label={t('settings.trayShow')} checked={on} onChange={tray => { if (!busy) void run('settings.set', { tray }) }} />
      {problem && <div className="settings-note" role="status"><p>{codeText(t, 'error', problem)}</p></div>}
      <Trouble error={error} notSaved={notSaved} />
    </Group>
  )
}

export function Folder({ general, text }: { general: General; text?: string }) {
  const { t } = useTranslation()
  const { backend, status, outputs } = useStore()
  const { busy, error, notSaved, run } = useAction()
  /** La carpeta de antes, después de cambiarla: para decir que sigue ahí. */
  const [before, setBefore] = useState<string>()
  const s = status.data
  if (!s) return null
  const change = async (path: string | null) => {
    const old = s.wallpapers_dir
    if (await run('folder.set', { path })) setBefore(old)
  }
  const choose = async () => {
    const path = await backend.pickFolder()
    if (path) await change(path)
  }
  const lost = (outputs.data?.items ?? []).flatMap((o, n) => o.problem === 'wallpaper_not_found' ? [n + 1] : [])
  return (
    <Group title={t('settings.folder')} text={text ?? t('settings.folderText')}>
      <div className="settings-folder">
        <b className="wrap">{s.wallpapers_dir}</b>
        <span className={s.wallpapers_dir_exists ? 'muted' : 'is-warn'}>
          {s.wallpapers_dir_exists ? t('settings.wallpapersValue', { valid: s.valid, invalid: s.invalid }) : t('settings.folderMissing')}
        </span>
      </div>
      <div className="settings-actions">
        <button type="button" className="ms-ghost" aria-disabled={busy} onClick={() => void choose()}>{t(busy ? 'settings.folderBusy' : 'settings.folderChoose')}</button>
        {!general.default_folder && <button type="button" className="ms-ghost" aria-disabled={busy} onClick={() => void change(null)}>{t('settings.folderUsual')}</button>}
      </div>
      {(before && before !== s.wallpapers_dir || lost.length > 0) && (
        <div className="settings-note" role="status">
          {before && before !== s.wallpapers_dir && <p>{t('settings.folderChanged', { folder: before })}</p>}
          {s.valid === 0 && s.wallpapers_dir_exists && <p>{t('settings.folderNone')}</p>}
          {lost.length > 0 && <p>{t('settings.folderLost', { count: lost.length, screens: lost.join(', ') })}</p>}
        </div>
      )}
      <Trouble error={error} notSaved={notSaved} />
    </Group>
  )
}

const LIMITS = [0, 60, 30, 24, 15]

function Videos() {
  const { t } = useTranslation()
  const { status } = useStore()
  const saver = useSetting<General>('settings.set', status.data?.settings)
  const playback = usePlayback()
  const limit = playback.value?.fps_limit ?? 0
  const mode = saver.value?.video_saver ?? ''
  // Uno puesto con `ctl` puede no estar entre los de siempre.
  const limits = LIMITS.includes(limit) ? LIMITS : [...LIMITS, limit].sort((a, b) => (b || 999) - (a || 999))
  return (
    <Group title={t('settings.videos')} text={t('settings.videosText')}>
      <div className="settings-field">
        <Segmented
          label={t('settings.saver')} value={mode} onChange={v => void saver.set({ video_saver: v })}
          options={(['auto', 'on', 'off'] as const).map(v => ({ value: v as string, label: t(`settings.saver_${v}`) }))}
        />
        {mode && <p className="muted">{t(`settings.saverText_${mode}`)}</p>}
        <Trouble error={saver.error} notSaved={saver.notSaved} />
      </div>
      {playback.value && (
        <div className="settings-field">
          <Segmented
            label={t('settings.fps')} value={String(limit)} onChange={v => void playback.set({ fps_limit: +v })}
            options={limits.map(n => ({ value: String(n), label: n ? String(n) : t('settings.fpsNone') }))}
          />
          <p className="muted">{t('settings.fpsText')}</p>
          {playback.value.fps_by_copy && <p className="muted">{t('settings.fpsCopy')}</p>}
          {!playback.value.supported && <p className="is-warn">{t('panel.playbackUnsupported')}</p>}
          <Trouble error={playback.error} notSaved={playback.notSaved} />
        </div>
      )}
    </Group>
  )
}

const LEVELS = ['error', 'warn', 'info', 'debug', 'trace'] as const

function Log({ general }: { general: General }) {
  const { t } = useTranslation()
  const { value, set, error, notSaved } = useSetting<General>('settings.set', general)
  const open = useAction()
  return (
    <Group title={t('settings.log')} text={t('settings.logText')}>
      <div className="settings-field">
        <Segmented
          label={t('settings.logLevel')} value={value?.log_level} onChange={v => void set({ log_level: v })}
          options={LEVELS.map(v => ({ value: v as string, label: t(`settings.log_${v}`) }))}
        />
        {value?.log_level_forced
          ? <p className="is-warn">{t('settings.logForced')}</p>
          : <p className="muted">{t('settings.logLevelText')}</p>}
        <Trouble error={error} notSaved={notSaved} />
      </div>
      <div className="settings-folder"><b className="wrap">{general.logs_dir}</b></div>
      <div className="settings-actions">
        <button type="button" className="ms-ghost" aria-disabled={open.busy} onClick={() => void open.run('logs.open')}>{t('settings.logOpen')}</button>
      </div>
      <Trouble error={open.error} notSaved={false} />
    </Group>
  )
}

function Service({ onWelcome }: { onWelcome: () => void }) {
  const { t } = useTranslation()
  const { daemon, status } = useStore()
  const s = daemon.state === 'on' ? status.data : undefined
  const state = { connecting: 'connecting', on: 'on', off: 'off', incompatible: 'outdated' }[daemon.state]
  const rows: [string, string][] = [[t('settings.state'), t(`daemon.${state}`)]]
  if (s) {
    rows.push(
      [t('settings.version'), s.version],
      [t('settings.desktop'), [s.desktop || t('settings.unknown'), s.session].filter(Boolean).join(', ')],
    )
    // Con un servicio anterior no está la sección de la carpeta.
    if (!s.settings) rows.push(
      [t('settings.folder'), s.wallpapers_dir],
      [t('settings.wallpapers'), t('settings.wallpapersValue', { valid: s.valid, invalid: s.invalid })],
    )
    rows.push([t('settings.power'), s.power === 'ac' || s.power === 'battery' ? t(`settings.power_${s.power}`) : t('settings.unknown')])
  }
  return (
    <Group title={t('settings.service')} text={t('settings.serviceText')}>
      <dl className="facts">{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd className="wrap">{v}</dd></div>)}</dl>
      <div className="settings-actions"><button type="button" className="ms-ghost" onClick={onWelcome}>{t('welcome.again')}</button></div>
    </Group>
  )
}

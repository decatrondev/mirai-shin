import { useEffect, useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Logo } from '@mirai-shin/ui'
import { LoadError, SurfaceNote } from '../DaemonGate'
import { ImportRows } from '../library/ImportRows'
import { Folder, Startup } from '../sections/Settings'
import { useStore } from '../store'
import { codeText, desktopName } from '../text'
import type { LibraryItem } from '../types'
import picture from '../../../../assets/example/brasa.webp'
import { CodecDocs, CodecHelp, playsVideos, systemLines, untested, useSystem } from './system'
import { useStart } from './useStart'
import { STEPS, type Welcome as Props } from './useWelcome'

/** La bienvenida: ocupa el lugar de la biblioteca. Nada cambia sin que la persona lo elija. */
export function Welcome(welcome: Props) {
  const { daemon, status, reload } = useStore()
  if (daemon.state !== 'on') return <Hello {...welcome} />
  if (!status.data) return status.error ? <LoadError code={status.error} onRetry={reload} /> : null
  switch (welcome.step) {
    case 'device': return <Device {...welcome} />
    case 'folder': return <Places {...welcome} />
    case 'first': return <First {...welcome} />
  }
}

/** Una pantalla. El foco va a su título: así el lector de pantalla anuncia el cambio. */
function Page({ title, step, art, children, actions }: { title: string; step?: Props['step']; art?: ReactNode; children: ReactNode; actions: ReactNode }) {
  const { t } = useTranslation()
  const head = useRef<HTMLHeadingElement>(null)
  useEffect(() => { head.current?.focus() }, [title])
  return (
    <div className="welcome">
      {art}
      <header>
        {step && <span className="muted">{t('welcome.step', { now: STEPS.indexOf(step) + 1, total: STEPS.length })}</span>}
        <h1 ref={head} tabIndex={-1}>{title}</h1>
      </header>
      {children}
      <div className="welcome-actions">{actions}</div>
    </div>
  )
}

const Skip = ({ finish }: Props) => {
  const { t } = useTranslation()
  return <button type="button" className="link welcome-skip" onClick={finish}>{t('welcome.skip')}</button>
}

function Hello(welcome: Props) {
  const { t } = useTranslation()
  const { step, error, start } = useStart()
  return (
    <Page
      title={t('welcome.title')} art={<Logo size="5rem" />}
      actions={(
        <>
          <button type="button" className="ms-action" disabled={step === 'starting'} onClick={() => void start()}>{t(step === 'starting' ? 'daemon.starting' : 'welcome.start')}</button>
          <Skip {...welcome} />
        </>
      )}
    >
      <p>{t('welcome.text')}</p>
      <p>{t('welcome.startText')}</p>
      {step === 'slow' && <p className="is-warn" role="status">{t('daemon.slow')}</p>}
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
    </Page>
  )
}

const SIGNS = { yes: '✓', no: '✗', note: '!' }

function Device(welcome: Props) {
  const { t, i18n } = useTranslation()
  const { status, outputs } = useStore()
  const look = useSystem()
  const s = status.data!
  const shown = s.surface_available
  return (
    <Page
      title={t('welcome.device', { desktop: desktopName(s.desktop) || t('settings.unknown') })} step="device"
      actions={<><button type="button" className="ms-action" onClick={() => welcome.go('folder')}>{t('welcome.next')}</button><Skip {...welcome} /></>}
    >
      {!shown && (
        <>
          <SurfaceNote />
          {outputs.data?.surface === 'kde_plugin_needs_restart' && <p>{t('welcome.comeBack')}</p>}
          {outputs.data?.surface !== 'kde_plugin_needs_restart' && outputs.data?.surface !== 'desktop_waiting' && <p>{t('welcome.prepare')}</p>}
        </>
      )}
      {shown && (look.data || look.error) && (
        <ul className="welcome-lines">
          {systemLines(t, i18n.language, s, look.data).map(l => (
            <li key={l.text} data-kind={l.kind}>
              <b aria-label={t(`welcome.sign_${l.kind}`)} role="img">{SIGNS[l.kind]}</b>
              <div><p>{l.text}</p>{l.docs && <CodecDocs distro={l.docs} />}</div>
            </li>
          ))}
        </ul>
      )}
      {shown && untested(s) && <p className="muted">{t('welcome.untested')}</p>}
    </Page>
  )
}

function Places(welcome: Props) {
  const { t } = useTranslation()
  const { status } = useStore()
  const look = useSystem()
  const general = status.data?.settings
  const off = general?.autostart.state === 'off'
  return (
    <Page
      title={t('welcome.places')} step="folder"
      actions={(
        <>
          <button type="button" className="ms-action" onClick={() => welcome.go('first')}>{t('welcome.next')}</button>
          <button type="button" className="ms-ghost" onClick={() => welcome.go('device')}>{t('welcome.back')}</button>
          <Skip {...welcome} />
        </>
      )}
    >
      {general && (
        <div className="welcome-groups">
          <Folder general={general} text={t('welcome.folderText')} />
          <Startup general={general} text={`${t(off ? 'welcome.startupOff' : 'settings.startupText')}${look.data?.flatpak && off ? ` ${t('welcome.startupAsk')}` : ''}`} />
        </div>
      )}
    </Page>
  )
}

function First(welcome: Props) {
  const { t } = useTranslation()
  const { backend, imports, outputs, status, reload } = useStore()
  const look = useSystem()
  const [busy, setBusy] = useState<'all' | 'keep'>()
  const [error, setError] = useState<string>()
  const [applied, setApplied] = useState<string>()
  const title = t('welcome.example')
  // Sin dónde o sin con qué mostrar un video, solo se ofrece agregarlo.
  const shown = !!status.data?.surface_available && playsVideos(status.data, look.data)
  const many = (outputs.data?.items.length ?? 0) > 1

  const use = async (everywhere: boolean) => {
    if (busy) return
    setBusy(everywhere ? 'all' : 'keep')
    setError(undefined)
    try {
      const { folder } = await backend.call<LibraryItem>('library.example', { title })
      if (everywhere) await backend.call('wallpaper.set', { folder })
      welcome.seal()
      reload()
      if (everywhere) setApplied(folder)
      else welcome.finish()
    } catch (e) {
      setError(String(e))
    }
    setBusy(undefined)
  }
  const pick = async () => {
    const files = await backend.pickFiles(t('import.files'))
    if (!files.length) return
    void imports.add(files)
    welcome.finish()
  }

  if (applied) return <Done folder={applied} {...welcome} />
  const mine = (main: boolean) => <button type="button" className={main ? 'ms-action' : 'ms-ghost'} onClick={() => void pick()}>{t('import.button')}</button>
  const example = look.data?.example
  return (
    <Page
      title={t('welcome.first')} step="first"
      actions={(
        <>
          {example === false && mine(true)}
          <button type="button" className="ms-ghost" onClick={() => welcome.go('folder')}>{t('welcome.back')}</button>
          <button type="button" className="link welcome-skip" onClick={welcome.finish}>{t('welcome.without')}</button>
        </>
      )}
    >
      {example && (
        <section className="welcome-example">
          <img src={picture} alt="" width={1280} height={720} />
          <div>
            <h2>{title}</h2>
            <p className="muted">{t('welcome.exampleText')}</p>
            <div className="settings-actions">
              {shown && <button type="button" className="ms-action" aria-disabled={!!busy} onClick={() => void use(true)}>{t(busy === 'all' ? 'welcome.applying' : many ? 'welcome.applyAll' : 'welcome.apply')}</button>}
              <button type="button" className={shown ? 'ms-ghost' : 'ms-action'} aria-disabled={!!busy} onClick={() => void use(false)}>{t(busy === 'keep' ? 'welcome.applying' : 'welcome.keep')}</button>
            </div>
            {shown && <p className="muted">{t('welcome.replaces', { button: t(many ? 'monitors.clearAll' : 'monitors.clear') })}</p>}
            {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
          </div>
        </section>
      )}
      {example && <div className="welcome-own"><p>{t('welcome.own')}</p>{mine(false)}</div>}
      {example === false && <p>{t('library.emptyText')}</p>}
      {look.error && <div className="welcome-own">{mine(true)}</div>}
      <ImportRows />
    </Page>
  )
}

/** Ya está puesto: cómo verlo y, si algo pasa con él, qué. */
function Done({ folder, finish }: Props & { folder: string }) {
  const { t } = useTranslation()
  const { outputs } = useStore()
  const screens = (outputs.data?.items ?? []).filter(o => o.wallpaper === folder)
  const problem = screens.find(o => o.problem)?.problem
  const paused = screens.find(o => o.paused)
  return (
    <Page title={t(problem ? 'welcome.doneBad' : 'welcome.done')} actions={<button type="button" className="ms-action" onClick={finish}>{t('explore.go')}</button>}>
      {problem
        ? <div className="note" role="status"><p>{codeText(t, 'problem', problem)}</p><CodecHelp problem={problem} /></div>
        : <p>{t('welcome.doneText')}</p>}
      {!problem && paused && (
        <p className="muted" role="status">
          {t('welcome.still', { reason: paused.paused === 'app' && paused.paused_app ? t('pause.app', { app: paused.paused_app }) : codeText(t, 'pause', paused.paused!) })}
        </p>
      )}
    </Page>
  )
}

import { useEffect, useState } from 'react'
import type { TFunction } from 'i18next'
import { useTranslation } from 'react-i18next'
import docs from '../../docs.json'
import { useStore, type Loaded } from '../store'
import { codeText } from '../text'
import type { Pauses, Status, SystemLook } from '../types'

/** Qué tiene el equipo para los videos. Se pide una vez, al mostrarlo. */
export function useSystem(wanted = true): Loaded<SystemLook> {
  const { backend, daemon } = useStore()
  const [look, setLook] = useState<Loaded<SystemLook>>({})
  const on = daemon.state === 'on'
  useEffect(() => {
    if (!wanted || !on) return
    let here = true
    backend.call<SystemLook>('system.look').then(data => { if (here) setLook({ data }) }, e => { if (here) setLook({ error: String(e) }) })
    return () => { here = false }
  }, [backend, on, wanted])
  return look
}

const noHevc = (look?: SystemLook) => !!look && look.ffmpeg && look.hevc === false && !look.flatpak

/** Abre la parte de la documentación que dice cómo leer HEVC en esta distribución. */
export function CodecDocs({ distro }: { distro: SystemLook['distro'] }) {
  const { t, i18n } = useTranslation()
  const { backend } = useStore()
  const [failed, setFailed] = useState(false)
  const language = i18n.resolvedLanguage === 'en' ? 'en' : 'es'
  const section = `hevc_${distro}` as keyof typeof docs.es
  const open = () => { setFailed(false); backend.openDocs(section, language).catch(() => setFailed(true)) }
  return (
    <>
      <button type="button" className="ms-ghost" onClick={open}>{t('welcome.hevcHow')}</button>
      {failed && <span className="is-bad" role="alert">{t('guide.docsFailed')} <span className="wrap">{docs.base + docs[language][section]}</span></span>}
    </>
  )
}

/** Junto a un video que no se pudo mostrar: solo si a este equipo le falta con qué leer HEVC. */
export function CodecHelp({ problem }: { problem: string | null }) {
  const { t } = useTranslation()
  const wanted = problem === 'video_no_decoder' || problem === 'copy_failed'
  const { data } = useSystem(wanted)
  if (!wanted || !data || !noHevc(data)) return null
  return <span className="codec-help"><span>{t('welcome.noHevc')}</span><CodecDocs distro={data.distro} /></span>
}

export type Line = { kind: 'yes' | 'no' | 'note'; text: string; docs?: SystemLook['distro'] }

/** Cuántas líneas entran. */
const MAX_LINES = 4

/** Con qué se pausa solo ahora, sin lo que este equipo no avisa. */
function pausesText(t: TFunction, language: string, s: Status, p: Pauses): string | null {
  const reasons = [
    p.on_maximized && 'maximized', p.on_fullscreen && 'fullscreen',
    p.on_battery && s.power !== 'unavailable' && 'battery', p.on_lock && s.lock !== 'unavailable' && 'lock',
  ].filter(Boolean).map(r => t(`welcome.pause_${r}`))
  return reasons.length ? t('welcome.pauses', { reasons: new Intl.ListFormat(language, { type: 'disjunction' }).format(reasons) }) : null
}

/** En KDE los videos los reproduce Plasma: ahí libmpv solo hace las miniaturas. */
export const playsVideos = (s: Status, look?: SystemLook) => s.surface === 'plasma' || look?.mpv !== false

/** Qué funciona y qué no en este equipo: primero lo que sí. Un escritorio sin fondos se explica aparte. */
export function systemLines(t: TFunction, language: string, s: Status, look?: SystemLook): Line[] {
  const plasma = s.surface === 'plasma'
  const videos = playsVideos(s, look)
  const yes: Line[] = [{ kind: 'yes', text: t(videos ? 'welcome.works' : 'welcome.worksImages') }]
  const pauses = videos && s.pause && pausesText(t, language, s, s.pause)
  const bad: Line[] = []
  if (look?.mpv === false) bad.push({ kind: 'no', text: t(s.desktop === 'Windows' ? 'welcome.noFile' : plasma ? 'welcome.noMpvPlasma' : 'welcome.noMpv', { file: 'libmpv-2.dll' }) })
  if (look?.ffmpeg === false) bad.push({ kind: 'no', text: t(s.desktop === 'Windows' ? 'welcome.noFile' : 'welcome.noFfmpeg', { file: 'ffmpeg.exe' }) })
  if (look && noHevc(look)) bad.push({ kind: 'no', text: t('welcome.noHevc'), docs: look.distro })
  const rules = s.pause?.windows?.rules_problem
  if (rules) bad.push({ kind: 'no', text: t('welcome.noRules', { reason: codeText(t, 'error', rules) }) })
  if (look?.no_real_gpu) bad.push({ kind: 'note', text: t('welcome.noGpu') })
  if (pauses && bad.length < MAX_LINES - 1) yes.push({ kind: 'yes', text: pauses })
  return [...yes, ...bad].slice(0, MAX_LINES)
}

/** Escritorios donde nadie lo probó todavía. */
export const untested = (s: Status) =>
  s.desktop.split(':').some(d => d.toLowerCase() === 'hyprland') || s.pause?.windows?.rules_problem === 'rules_old_plasma'

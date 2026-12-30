import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useStore } from './store'
import { stateText, titleOf, usageText } from './text'
import { desktopName, UsageDialog } from './UsageDialog'
import { useStats } from './useStats'
import type { DaemonState, Usage } from './types'

const LABEL: Record<DaemonState['state'], string> = { connecting: 'connecting', on: 'on', off: 'off', incompatible: 'outdated' }

/** Qué muestra cada monitor, en qué escritorio, cuánto gasta y si el servicio está encendido. */
export function StatusBar() {
  const { t } = useTranslation()
  const { daemon, outputs, library, status } = useStore()
  const on = daemon.state === 'on'
  const note = (text: string | null) => text && ` (${text[0].toLowerCase()}${text.slice(1)})`
  const shown = (outputs.data?.items ?? []).map((o, i) => ({ o, n: i + 1 })).filter(({ o }) => o.wallpaper)

  return (
    <footer className="status" aria-label={t('status.label')}>
      <div className="status-screens">
        {on && shown.map(({ o, n }) => (
          <span key={o.name} className={o.paused || o.problem ? 'is-paused' : undefined}>
            <b>{n}</b> {titleOf(library.data, o.wallpaper)}{note(stateText(t, o))}
          </span>
        ))}
        {on && outputs.data && shown.length === 0 && <span>{t('status.noScreens')}</span>}
      </div>
      {on && <Consumption />}
      {on && status.data?.desktop && <span className="status-desktop">{desktopName(status.data.desktop)}</span>}
      <span className="status-daemon" data-state={daemon.state} role="status">{t(`daemon.${LABEL[daemon.state]}`)}</span>
    </footer>
  )
}

/** El consumo real. Al hacer clic se explica qué cuenta cada cifra. */
function Consumption() {
  const { t, i18n } = useTranslation()
  const stats = useStats()
  const [open, setOpen] = useState(false)
  if (stats === 'waiting') return <span className="status-usage">{t('usage.waiting')}</span>
  if (stats === 'unavailable') return <span className="status-usage">{t('usage.old')}</span>
  const { service, desktop } = stats

  const figures = (u: Usage) => {
    const text = usageText(t, i18n.language, u)
    return (['cpu', 'gpu', 'memory'] as const).map(k => <span key={k}>{t(`usage.${k}`)} <b>{text[k]}</b></span>)
  }
  return (
    <>
      <button type="button" className="status-usage" title={t('usage.open')} onClick={() => setOpen(true)}>
        <span className="usage-group">{desktop && <span>{t('usage.service')}</span>}{figures(service)}</span>
        {desktop && <span className="usage-group"><span>Plasma</span>{desktop.problem ? <b>{t('usage.none')}</b> : figures(desktop.usage)}</span>}
      </button>
      {open && <UsageDialog stats={stats} onClose={() => setOpen(false)} />}
    </>
  )
}

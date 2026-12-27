import { useTranslation } from 'react-i18next'
import { useStore } from './store'
import { codeText, titleOf } from './text'
import type { DaemonState } from './types'

const LABEL: Record<DaemonState['state'], string> = { connecting: 'connecting', on: 'on', off: 'off', incompatible: 'outdated' }

/** Qué muestra cada monitor y si el servicio está encendido. El consumo llega en el paso 4.7. */
export function StatusBar() {
  const { t } = useTranslation()
  const { daemon, outputs, library } = useStore()
  const on = daemon.state === 'on'
  const shown = (outputs.data?.items ?? []).map((o, i) => ({ o, n: i + 1 })).filter(({ o }) => o.wallpaper)

  return (
    <footer className="status" aria-label={t('status.label')}>
      <div className="status-screens">
        {on && shown.map(({ o, n }) => (
          <span key={o.name} className={o.paused || o.problem ? 'is-paused' : undefined}>
            <b>{n}</b> {titleOf(library.data, o.wallpaper)}{o.paused && ` (${t('monitors.paused', { reason: codeText(t, 'pause', o.paused) }).toLowerCase()})`}
          </span>
        ))}
        {on && outputs.data && shown.length === 0 && <span>{t('status.noScreens')}</span>}
      </div>
      <span className="status-daemon" data-state={daemon.state} role="status">{t(`daemon.${LABEL[daemon.state]}`)}</span>
    </footer>
  )
}

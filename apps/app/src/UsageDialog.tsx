import { useTranslation } from 'react-i18next'
import { Dialog } from './lists/Dialog'
import { usageText } from './text'
import type { Stats, Usage } from './types'

/** Qué cuenta cada cifra de la barra y por qué falta alguna. */
export function UsageDialog({ stats, onClose }: { stats: Stats; onClose: () => void }) {
  const { t, i18n } = useTranslation()
  const { service, desktop } = stats
  const row = (name: string, u: Usage) => {
    const text = usageText(t, i18n.language, u)
    return <tr><th scope="row">{name}</th><td>{text.cpu}</td><td>{text.gpu}</td><td>{text.memory}</td></tr>
  }
  const noGpu = service.gpu === null || (desktop && !desktop.problem && desktop.usage.gpu === null)

  return (
    <Dialog title={t('usage.title')} onClose={onClose}>
      <table className="usage-table">
        <thead><tr><td /><th scope="col">{t('usage.cpu')}</th><th scope="col">{t('usage.gpu')}</th><th scope="col">{t('usage.memory')}</th></tr></thead>
        <tbody>
          {row(t('usage.service'), service)}
          {desktop && row(t('usage.plasma'), desktop.usage)}
        </tbody>
      </table>
      <p className="quiet">{t('usage.what')}</p>
      {desktop && <p className="quiet">{desktop.problem ? t([`usage.problem.${desktop.problem}`, 'usage.problem.other'], { code: desktop.problem }) : t('usage.plasmaWhat')}</p>}
      {noGpu && <p className="quiet">{t('usage.noGpu')}</p>}
      <p className="quiet">{t('usage.when')}</p>
      <div className="dialog-actions"><button type="button" className="ms-ghost" onClick={onClose}>{t('usage.close')}</button></div>
    </Dialog>
  )
}

/** `XDG_CURRENT_DESKTOP` puede traer varios nombres: el primero es el propio. */
export const desktopName = (desktop: string) => {
  const name = desktop.split(':')[0]
  return name === 'KDE' ? 'KDE Plasma' : name
}

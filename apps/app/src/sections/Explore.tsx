import { useTranslation } from 'react-i18next'
import { Notice } from '@mirai-shin/ui'
import type { Section } from '../types'

export function Explore({ onGo }: { onGo: (s: Section) => void }) {
  const { t } = useTranslation()
  return (
    <>
      <h1>{t('explore.title')}</h1>
      <Notice title={t('explore.soonTitle')} actions={<button type="button" className="ms-ghost" onClick={() => onGo('library')}>{t('explore.go')}</button>}>
        <p>{t('explore.soonText')}</p>
      </Notice>
    </>
  )
}

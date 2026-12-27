import { useTranslation } from 'react-i18next'
import { Notice } from '@mirai-shin/ui'

export function Lists() {
  const { t } = useTranslation()
  return (
    <>
      <h1>{t('lists.title')}</h1>
      <Notice title={t('lists.soonTitle')}><p>{t('lists.soonText')}</p></Notice>
    </>
  )
}

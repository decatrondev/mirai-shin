import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Segmented } from '@mirai-shin/ui'
import { LANGS, type Lang } from '@mirai-shin/i18n'
import i18n from '../i18n'
import { resolveLanguage, saveLanguage, saveTheme, savedLanguage, savedTheme, type Language, type Theme } from '../prefs'
import { useStore } from '../store'

export function Settings() {
  const { t } = useTranslation()
  const [theme, setTheme] = useState<Theme>(savedTheme)
  const [language, setLanguage] = useState<Language>(savedLanguage)

  return (
    <>
      <h1>{t('settings.title')}</h1>
      <section className="group">
        <h2>{t('settings.look')}</h2>
        <Segmented
          label={t('settings.theme')} value={theme} onChange={v => { setTheme(v); saveTheme(v) }}
          options={[{ value: 'dark', label: t('settings.dark') }, { value: 'light', label: t('settings.light') }, { value: 'system', label: t('settings.system') }]}
        />
        <Segmented
          label={t('settings.language')} value={language}
          onChange={v => { setLanguage(v); saveLanguage(v); void i18n.changeLanguage(resolveLanguage(v)) }}
          options={[{ value: 'system', label: t('settings.system') }, ...(Object.keys(LANGS) as Lang[]).map(l => ({ value: l, label: LANGS[l] }))]}
        />
      </section>
      <Service />
    </>
  )
}

function Service() {
  const { t } = useTranslation()
  const { daemon, status } = useStore()
  const s = daemon.state === 'on' ? status.data : undefined
  const state = { connecting: 'connecting', on: 'on', off: 'off', incompatible: 'outdated' }[daemon.state]
  const rows: [string, string][] = [[t('settings.state'), t(`daemon.${state}`)]]
  if (s) {
    rows.push(
      [t('settings.version'), s.version],
      [t('settings.desktop'), [s.desktop || t('settings.unknown'), s.session].filter(Boolean).join(', ')],
      [t('settings.folder'), s.wallpapers_dir],
      [t('settings.wallpapers'), t('settings.wallpapersValue', { valid: s.valid, invalid: s.invalid })],
      [t('settings.power'), s.power === 'ac' || s.power === 'battery' ? t(`settings.power_${s.power}`) : t('settings.unknown')],
    )
  }
  return (
    <section className="group">
      <h2>{t('settings.service')}</h2>
      <p className="muted">{t('settings.serviceText')}</p>
      <dl className="facts">{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd className="wrap">{v}</dd></div>)}</dl>
    </section>
  )
}

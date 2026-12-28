import { useCallback, useEffect, useState } from 'react'
import { LANGS } from '@mirai-shin/i18n'
import i18n from './i18n'
import { languageSent, markLanguageSent, resolveLanguage, savedLanguage, saveLanguage, type Language } from './prefs'
import type { Store } from './store'

/** El idioma de la ventana, igual al de los ajustes del servicio. Lo elegido aquí con el servicio apagado se le cuenta al conectarse. */
export function useLanguage({ backend, daemon, status }: Store) {
  const [language, setLanguage] = useState<Language>(savedLanguage)
  const on = daemon.state === 'on'
  const theirs = status.data?.settings?.language

  const send = useCallback(async (l: Language) => {
    try {
      await backend.call('settings.set', { language: l })
      markLanguageSent(l)
    } catch { /* Se vuelve a intentar en la próxima conexión. */ }
  }, [backend])

  const show = useCallback((l: Language) => {
    saveLanguage(l)
    setLanguage(l)
    void i18n.changeLanguage(resolveLanguage(l))
  }, [])

  useEffect(() => {
    if (!on || theirs === undefined) return
    const mine = savedLanguage()
    if (!languageSent()) { void send(mine); return }
    if (theirs !== mine && (theirs === 'system' || theirs in LANGS)) { markLanguageSent(theirs as Language); show(theirs as Language) }
  }, [on, theirs, send, show])

  const choose = useCallback((l: Language) => {
    show(l)
    if (on && theirs !== undefined) void send(l)
  }, [on, theirs, send, show])

  return { language, choose }
}

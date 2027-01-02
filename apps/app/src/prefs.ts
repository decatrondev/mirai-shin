/* Lo que se elige en Ajustes y solo le importa a esta ventana. Se guarda en el propio WebView. */
import { LANGS, type Lang } from '@mirai-shin/i18n'

export type Theme = 'dark' | 'light' | 'system'
export type Language = Lang | 'system'

const read = (key: string) => { try { return localStorage.getItem(key) } catch { return null } }
const write = (key: string, value: string) => { try { localStorage.setItem(key, value) } catch { /* vale hasta cerrar */ } }

const light = matchMedia('(prefers-color-scheme: light)')

export function savedTheme(): Theme {
  const t = read('theme')
  return t === 'light' || t === 'system' ? t : 'dark'
}

export function applyTheme(theme: Theme) {
  const isLight = theme === 'light' || (theme === 'system' && light.matches)
  if (isLight) document.documentElement.dataset.theme = 'light'
  else delete document.documentElement.dataset.theme
}

export function saveTheme(theme: Theme) {
  write('theme', theme)
  applyTheme(theme)
}

// Con «Como el sistema», cambia en el momento en que cambia el sistema.
light.addEventListener('change', () => applyTheme(savedTheme()))

export function savedLanguage(): Language {
  const l = read('lang')
  return l && l in LANGS ? (l as Lang) : 'system'
}

/** Con «Como el sistema»: español si el sistema está en español; si no, inglés. */
export const resolveLanguage = (l: Language): Lang =>
  l === 'system' ? (navigator.language.toLowerCase().startsWith('es') ? 'es' : 'en') : l

export const saveLanguage = (l: Language) => write('lang', l)

/* La bienvenida: `open` mientras se está viendo, `done` si terminó y el servicio todavía no lo sabe. Sin marca, manda el servicio. */
export const welcomeMark = () => read('welcome')
export const markWelcome = (mark: 'open' | 'done') => write('welcome', mark)
export const clearWelcomeMark = () => { try { localStorage.removeItem('welcome') } catch { /* vale hasta cerrar */ } }

/* El idioma también lo usa `miraishin-ctl`, así que vive en los ajustes del servicio. Aquí queda una
   copia para abrir la ventana ya en ese idioma, y si se cambió sin servicio, falta contárselo. */
export const languageSent = () => read('lang') === null || read('lang-sent') === read('lang')
export const markLanguageSent = (l: Language) => write('lang-sent', l)

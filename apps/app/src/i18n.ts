import i18n from 'i18next'
import { initReactI18next } from 'react-i18next'
import { app } from '@mirai-shin/i18n'
import brand from '@brand'
import { resolveLanguage, savedLanguage } from './prefs'

const setHtmlLang = (l: string) => { document.documentElement.lang = l }
i18n.on('languageChanged', setHtmlLang)

void i18n.use(initReactI18next).init({
  resources: { es: { translation: app.es }, en: { translation: app.en } },
  lng: resolveLanguage(savedLanguage()),
  fallbackLng: 'es',
  interpolation: {
    escapeValue: false,
    // El nombre está disponible en todos los textos como {{brand}}.
    defaultVariables: { brand: brand.name },
  },
})

export default i18n

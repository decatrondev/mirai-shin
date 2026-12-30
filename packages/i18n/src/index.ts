import landingEs from '../locales/es/landing.json'
import landingEn from '../locales/en/landing.json'
import adminEs from '../locales/es/admin.json'
import adminEn from '../locales/en/admin.json'
import marcaEs from '../locales/es/marca.json'
import marcaEn from '../locales/en/marca.json'
import interfazEs from '../locales/es/interfaz.json'
import interfazEn from '../locales/en/interfaz.json'
import logoEs from '../locales/es/logo.json'
import logoEn from '../locales/en/logo.json'
import appEs from '../locales/es/app.json'
import appEn from '../locales/en/app.json'

// `native.json` no va aquí: son los avisos de la app antes de que exista su ventana (los lee Rust).

// Hoy salen es y en; sumar un idioma es una carpeta más en locales/ y una línea aquí.
export const LANGS = { es: 'Español', en: 'English' } as const
export type Lang = keyof typeof LANGS

export const landing = { es: landingEs, en: landingEn } satisfies Record<Lang, unknown>
export const admin = { es: adminEs, en: adminEn } satisfies Record<Lang, unknown>
export const marca = { es: marcaEs, en: marcaEn } satisfies Record<Lang, unknown>
export const interfaz = { es: interfazEs, en: interfazEn } satisfies Record<Lang, unknown>
export const logo = { es: logoEs, en: logoEn } satisfies Record<Lang, unknown>
export const app = { es: appEs, en: appEn } satisfies Record<Lang, unknown>

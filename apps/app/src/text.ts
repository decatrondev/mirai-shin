import type { TFunction } from 'i18next'
import type { LibraryItem, Output, Usage } from './types'

/** El texto de un código del daemon (`error.*`, `original.*`, `pause.*`, `problem.*`, `surface.*`), o el genérico si es uno que esta versión no conoce. */
export const codeText = (t: TFunction, group: 'error' | 'original' | 'pause' | 'problem' | 'surface' | 'thumbnail', code: string) =>
  t([`${group}.${code}`, `${group}.other`], { code })

/** Por qué está en pausa un monitor, o con la copia liviana. `null` si nada de eso. */
export const stateText = (t: TFunction, o: Output) =>
  o.paused === 'app' && o.paused_app ? t('monitors.paused', { reason: t('pause.app', { app: o.paused_app }) })
    : o.paused ? t('monitors.paused', { reason: codeText(t, 'pause', o.paused) })
    : o.light_app ? t('monitors.light', { app: o.light_app }) : null

/** Qué le pasa a un fondo: `código` o `código:campo` (docs/wallpaper-format.md). */
export const issueText = (t: TFunction, issue: string) => {
  const [code, field = ''] = issue.split(':')
  return t([`issue.${code}`, 'issue.other'], { code: issue, field })
}

/** Los títulos vistos desde que se abrió la ventana: un fondo puesto puede no estar en la carpeta de fondos de ahora. */
const seen = new Map<string, string>()
export const rememberTitles = (items: LibraryItem[]) => { for (const i of items) if (i.title) seen.set(i.folder, i.title); return items }

/** El título de un fondo por su carpeta; si no está en la biblioteca, el que tenía; si no se sabe, la carpeta. */
export const titleOf = (library: LibraryItem[] | undefined, folder: string | null) => {
  const item = library?.find(i => i.folder === folder)
  return (item ? item.title : folder && seen.get(folder)) || folder
}

/** Qué muestra un monitor: el título del fondo, que lo pusieron desde el escritorio, o que no hay. */
export const shownText = (t: TFunction, library: LibraryItem[] | undefined, o: Output) =>
  titleOf(library, o.wallpaper) ?? t(o.released ? 'monitors.released' : 'monitors.none')

/** Las cifras de consumo como se leen. Lo que no se sabe se dice; algo muy chico no se redondea a cero. La unidad va con un espacio que no se parte. */
export const usageText = (t: TFunction, language: string, u: Usage) => {
  const number = (n: number, digits: number) => n.toLocaleString(language, { maximumFractionDigits: digits })
  const percent = (n: number | null) => n === null ? t('usage.none')
    : n > 0 && n < 0.1 ? t('usage.under', { n: number(0.1, 1) }) : t('usage.percent', { n: number(n, n < 10 ? 1 : 0) })
  return { cpu: percent(u.cpu), gpu: percent(u.gpu), memory: u.memory === null ? t('usage.none') : `${number(Math.max(1, u.memory / 1048576), 0)}\u00a0MB` }
}

/** Lo que pesa un archivo, como se lee. */
export function weight(bytes: number, language: string): string {
  const [unit, size] = bytes >= 1e9 ? ['gigabyte', 1e9] : bytes >= 1e6 ? ['megabyte', 1e6] : ['kilobyte', 1e3]
  const value = Math.max(bytes / (size as number), .1)
  return new Intl.NumberFormat(language, { style: 'unit', unit: unit as string, maximumFractionDigits: value < 10 ? 1 : 0 }).format(value).replace(' ', '\u00a0')
}

/** Para buscar, sin tildes ni mayúsculas: «orbita» encuentra «Órbita». */
export const plain = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()

/** El nombre que le da el sistema a un monitor. Windows los llama «\\.\DISPLAY1». */
export const nameOf = (o: Output) => o.name.replace('\\\\.\\', '')

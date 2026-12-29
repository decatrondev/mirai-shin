import type { TFunction } from 'i18next'
import type { LibraryItem, Output } from './types'

/** El texto de un código del daemon (`error.*`, `pause.*`, `problem.*`, `surface.*`), o el genérico si es uno que esta versión no conoce. */
export const codeText = (t: TFunction, group: 'error' | 'pause' | 'problem' | 'surface' | 'thumbnail', code: string) =>
  t([`${group}.${code}`, `${group}.other`], { code })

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

/** Para buscar, sin tildes ni mayúsculas: «orbita» encuentra «Órbita». */
export const plain = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()

/** El nombre que le da el sistema a un monitor. Windows los llama «\\.\DISPLAY1». */
export const nameOf = (o: Output) => o.name.replace('\\\\.\\', '')

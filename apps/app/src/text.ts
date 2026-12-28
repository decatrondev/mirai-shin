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

/** El título de un fondo por su carpeta; si no está en la biblioteca o no tiene título, la carpeta. */
export const titleOf = (library: LibraryItem[] | undefined, folder: string | null) =>
  library?.find(i => i.folder === folder)?.title || folder

/** Para buscar, sin tildes ni mayúsculas: «orbita» encuentra «Órbita». */
export const plain = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()

/** El nombre que le da el sistema a un monitor. Windows los llama «\\.\DISPLAY1». */
export const nameOf = (o: Output) => o.name.replace('\\\\.\\', '')

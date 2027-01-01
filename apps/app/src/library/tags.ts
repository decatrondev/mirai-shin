import type { LibraryItem } from '../types'

/** Los mismos límites que pone el servicio (`core::tags`). */
export const TAG_MAX = 30
export const TAGS_MAX = 20

/** Las etiquetas en uso, con cuántos fondos tiene cada una: las más usadas primero. */
export function tagsInUse(items: LibraryItem[]): [string, number][] {
  const count = new Map<string, number>()
  for (const i of items) for (const tag of i.tags ?? []) count.set(tag, (count.get(tag) ?? 0) + 1)
  return [...count].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
}

import { useState } from 'react'
import type { Store } from '../store'
import type { LibraryItem, Output } from '../types'

export type Selection = {
  /** El fondo elegido en la grilla. */
  item: LibraryItem
  /** El monitor al que se aplicaría; sin ninguno a la vista, `undefined`. */
  output?: Output
  /** Su número, desde 1. */
  number: number
}

/** Qué fondo y qué monitor están elegidos. Sin elegir, el primer monitor y el fondo que ya tiene. */
export function useSelection({ daemon, library, outputs }: Store) {
  const [folder, pick] = useState<string>()
  const [name, aim] = useState<string>()
  const screens = outputs.data?.items ?? []
  const index = Math.max(0, screens.findIndex(o => o.name === name))
  const output: Output | undefined = screens[index]
  const usable = daemon.state === 'on' ? (library.data ?? []).filter(i => i.valid) : []
  const item = usable.find(i => i.folder === folder) ?? usable.find(i => i.folder === output?.wallpaper) ?? usable[0]
  const selection: Selection | undefined = item && { item, output, number: index + 1 }
  return { selection, pick, aim }
}

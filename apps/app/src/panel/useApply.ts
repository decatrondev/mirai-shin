import { useState } from 'react'
import { modeOf } from '../monitors/arrange'
import type { Store } from '../store'

export type Apply = {
  busy: boolean
  /** El error es de ese fondo en ese monitor (`null` = todos). */
  failed?: { folder: string; output: string | null; code: string }
  /** Pone un fondo en un monitor, o en todos con `null`. Responde si se pudo. */
  apply: (folder: string, output: string | null) => Promise<boolean>
}

/** Poner un fondo, con el botón del panel o soltando una miniatura sobre un monitor. De a uno. */
export function useApply({ backend, outputs, reloadOutputs }: Store): Apply {
  const [busy, setBusy] = useState(false)
  const [failed, setFailed] = useState<Apply['failed']>()
  const apply = async (folder: string, output: string | null) => {
    if (busy) return false
    const screens = outputs.data?.items ?? []
    const targets = output === null ? screens : screens.filter(o => o.name === output)
    setBusy(true)
    setFailed(undefined)
    let done = true
    try {
      await backend.call('wallpaper.set', { folder, output: output ?? undefined, mode: modeOf(targets) })
    } catch (e) {
      done = false
      setFailed({ folder, output, code: String(e) })
    }
    // Sin escritorio donde mostrarlo no hay aviso: se pide. El botón espera a saber cómo quedó.
    void reloadOutputs().finally(() => setBusy(false))
    return done
  }
  return { busy, failed, apply }
}

import { useCallback, useEffect, useRef, useState } from 'react'
import { clearWelcomeMark, markWelcome, welcomeMark } from '../prefs'
import type { Store } from '../store'

export const STEPS = ['device', 'folder', 'first'] as const
export type Step = typeof STEPS[number]

export type Welcome = {
  open: boolean
  /** Todavía no se sabe si toca: la biblioteca espera, para que no parpadee. */
  deciding: boolean
  step: Step
  go: (step: Step) => void
  /** Ya está vista: si la ventana se cierra ahora, no vuelve a salir. */
  seal: () => void
  /** Terminar o saltar. */
  finish: () => void
  /** Desde Ajustes: no cambia nada de lo elegido. */
  show: () => void
}

/** La bienvenida de la primera vez. Quién es nuevo lo decide el servicio, al crear la biblioteca; con el servicio
    apagado, la ventana solo mira si la biblioteca existe, y recuerda lo que no le pudo contar. */
export function useWelcome({ backend, daemon, status }: Store): Welcome {
  const [open, setOpen] = useState(false)
  const [step, go] = useState<Step>('device')
  const [fresh, setFresh] = useState<boolean>()
  /** Salió sola (y no desde Ajustes): al terminar hay que anotarlo. */
  const first = useRef(false)
  const sealed = useRef(false)
  const on = daemon.state === 'on'
  const settings = on ? status.data?.settings : undefined
  const pending = settings?.welcome

  useEffect(() => { backend.firstTime().then(setFresh, () => setFresh(false)) }, [backend])

  const tell = useCallback(async () => {
    try {
      const saved = await backend.call<{ not_saved?: boolean } | null>('settings.set', { welcome: false })
      // Si no lo pudo guardar, lo sigue recordando esta ventana.
      if (!saved?.not_saved) clearWelcomeMark()
    } catch { /* Se vuelve a intentar en la próxima conexión. */ }
  }, [backend])

  useEffect(() => {
    if (sealed.current) return
    const mark = welcomeMark()
    if (mark === 'done') {
      // Se saltó con el servicio apagado.
      if (pending !== undefined) { sealed.current = true; void tell() }
      return
    }
    if (pending || (daemon.state === 'off' && (fresh || mark === 'open'))) {
      first.current = true
      markWelcome('open')
      setOpen(true)
    } else if (pending === false && mark === 'open') clearWelcomeMark()
  }, [pending, daemon.state, fresh, tell])

  const seal = useCallback(() => {
    if (!first.current || sealed.current) return
    markWelcome('done')
    if (on) { sealed.current = true; void tell() }
  }, [on, tell])
  const finish = useCallback(() => { seal(); setOpen(false); go('device') }, [seal])
  const show = useCallback(() => { go('device'); setOpen(true) }, [])

  const deciding = !open && !sealed.current && welcomeMark() !== 'done' && (daemon.state === 'off' ? fresh === undefined : on && !status.data && !status.error)
  return { open: open && daemon.state !== 'incompatible', deciding, step, go, seal, finish, show }
}

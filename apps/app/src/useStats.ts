import { useEffect, useState } from 'react'
import { useStore } from './store'
import type { Stats } from './types'

/** Lo que tarda el sistema, como mucho, en volver a dibujar una ventana que se ve. */
const FRAME_MS = 1500

/** El consumo, o por qué todavía no está: `waiting` (recién se pide) o `unavailable` (el servicio es anterior). */
export type StatsState = Stats | 'waiting' | 'unavailable'

/**
 * Le pide al servicio que mida, solo mientras esta ventana se ve.
 *
 * No todos los sistemas dicen que una ventana está minimizada (en Wayland no se sabe), pero
 * ninguno la dibuja: si con un dato nuevo no llega el turno de dibujar, nadie la está viendo.
 * Ese turno queda pedido y llega cuando la ventana vuelve; mientras tanto no gasta nada.
 */
export function useStats(): StatsState {
  const { backend, daemon } = useStore()
  const on = daemon.state === 'on'
  const [stats, setStats] = useState<StatsState>('waiting')

  useEffect(() => {
    if (!on) return
    let alive = true
    let asked = false
    let frame = 0
    let late = 0
    const watch = (want: boolean) => {
      if (want === asked) return
      asked = want
      if (want) setStats(s => s === 'unavailable' ? s : 'waiting')
      backend.call('stats.watch', { on: want }).catch(() => { if (alive && want) setStats('unavailable') })
    }
    const look = () => {
      cancelAnimationFrame(frame)
      clearTimeout(late)
      if (document.hidden) { watch(false); return }
      late = window.setTimeout(() => watch(false), FRAME_MS)
      frame = requestAnimationFrame(() => { clearTimeout(late); watch(true) })
    }
    const off = backend.onEvent((name, data) => {
      if (name !== 'stats' || !asked) return
      setStats(data as Stats)
      look()
    })
    document.addEventListener('visibilitychange', look)
    look()
    return () => {
      alive = false
      off()
      cancelAnimationFrame(frame)
      clearTimeout(late)
      document.removeEventListener('visibilitychange', look)
      watch(false)
      setStats('waiting')
    }
  }, [backend, on])

  return stats
}

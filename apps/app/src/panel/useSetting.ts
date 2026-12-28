import { useCallback, useEffect, useRef, useState } from 'react'
import { useStore } from '../store'

/**
 * Un grupo de ajustes que vive en el servicio. El cambio se ve en el momento y se manda de a uno:
 * al arrastrar un control, lo que no llegó a salir se junta con lo siguiente. Con `id`, de qué lista es.
 */
export function useSetting<T extends object>(method: string, saved: T | null | undefined, id?: number) {
  const { backend } = useStore()
  const [draft, setDraft] = useState<Partial<T>>({})
  const [error, setError] = useState<string>()
  const [notSaved, setNotSaved] = useState(false)
  const next = useRef<Partial<T> | null>(null)
  const busy = useRef(false)

  // Llegó lo que vale de verdad: lo propio ya no hace falta.
  useEffect(() => { if (!busy.current) setDraft({}) }, [saved])

  const set = useCallback(async (patch: Partial<T>) => {
    setDraft(d => ({ ...d, ...patch }))
    next.current = { ...next.current, ...patch }
    if (busy.current) return
    busy.current = true
    setError(undefined)
    while (next.current) {
      const params = next.current
      next.current = null
      try {
        setNotSaved(!!(await backend.call<{ not_saved?: boolean }>(method, id === undefined ? params : { id, ...params })).not_saved)
      } catch (e) {
        next.current = null
        setError(String(e))
        setDraft({})
      }
    }
    busy.current = false
  }, [backend, method, id])

  return { value: saved ? { ...saved, ...draft } : undefined, set, error, notSaved }
}

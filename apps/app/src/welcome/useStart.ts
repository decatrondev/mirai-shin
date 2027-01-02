import { useEffect, useRef, useState } from 'react'
import { useStore } from '../store'

/** Si no se conectó en este tiempo después de encenderlo, se dice y se deja intentar otra vez. */
const SLOW_MS = 12_000

/** Encender el servicio. Al conectarse, quien lo muestra se va solo. */
export function useStart() {
  const { backend } = useStore()
  const [step, setStep] = useState<'idle' | 'starting' | 'slow'>('idle')
  const [error, setError] = useState<string>()
  const timer = useRef(0)
  useEffect(() => () => clearTimeout(timer.current), [])

  const start = async () => {
    setStep('starting')
    setError(undefined)
    clearTimeout(timer.current)
    try {
      await backend.start()
      timer.current = window.setTimeout(() => setStep('slow'), SLOW_MS)
    } catch (e) {
      setError(String(e))
      setStep('idle')
    }
  }
  return { step, error, start }
}

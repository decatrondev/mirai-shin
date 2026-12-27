import { useEffect, useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Logo, Notice } from '@mirai-shin/ui'
import { useStore } from './store'
import { codeText } from './text'

/** Si no se conectó en este tiempo después de encenderlo, se dice y se deja intentar otra vez. */
const SLOW_MS = 12_000

/** Muestra la sección solo con el servicio encendido; si no, explica qué pasa y cómo arreglarlo. */
export function DaemonGate({ children }: { children: ReactNode }) {
  const { t } = useTranslation()
  const { daemon } = useStore()
  switch (daemon.state) {
    case 'on': return children
    // Suele durar un instante: sin dibujo, para que no parpadee.
    case 'connecting': return <p className="quiet" role="status">{t('daemon.connecting')}</p>
    case 'incompatible': return (
      <Notice title={t('daemon.outdatedTitle')} art={<Logo size="5rem" />} live>
        <p>{t('daemon.outdatedText', { version: daemon.version })}</p><p>{t('daemon.outdatedCalm')}</p>
      </Notice>
    )
    case 'off': return <DaemonOff />
  }
}

function DaemonOff() {
  const { t } = useTranslation()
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
      // Al conectarse, esta pantalla se va sola.
      timer.current = window.setTimeout(() => setStep('slow'), SLOW_MS)
    } catch (e) {
      setError(String(e))
      setStep('idle')
    }
  }

  return (
    <Notice
      title={t('daemon.offTitle')} art={<Logo size="5rem" />} live
      actions={(
        <button type="button" className="ms-action" disabled={step === 'starting'} onClick={() => void start()}>
          {t(step === 'starting' ? 'daemon.starting' : 'daemon.start')}
        </button>
      )}
    >
      <p>{t('daemon.offText')}</p>
      <p>{t('daemon.offCalm')}</p>
      {step === 'slow' && <p className="is-warn">{t('daemon.slow')}</p>}
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
    </Notice>
  )
}

/** Un pedido que falló con el servicio encendido. */
export function LoadError({ code, onRetry }: { code: string; onRetry: () => void }) {
  const { t } = useTranslation()
  return (
    <Notice title={t('error.title')} live actions={<button type="button" className="ms-ghost" onClick={onRetry}>{t('error.retry')}</button>}>
      <p>{codeText(t, 'error', code)}</p>
    </Notice>
  )
}

/** Este escritorio no puede mostrar los fondos: por qué, y que lo elegido queda guardado. */
export function SurfaceNote() {
  const { t } = useTranslation()
  const { outputs } = useStore()
  if (!outputs.data || outputs.data.surface_available) return null
  return (
    <div className="note" role="status">
      <b>{t('surface.title')}</b>
      <p>{codeText(t, 'surface', outputs.data.surface)}</p>
      <p>{t('surface.saved')}</p>
    </div>
  )
}

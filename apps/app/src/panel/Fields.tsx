import { useTranslation } from 'react-i18next'
import { CheckField, RangeField } from '@mirai-shin/ui'
import { useStore } from '../store'
import { codeText } from '../text'
import type { Pauses, Playback } from '../types'
import { AppRules } from './AppRules'
import { useSetting } from './useSetting'

/** Lo que recorren los controles. El servicio acepta más: si ya vale más, el control llega hasta ahí. */
const SPEED = [.25, 2] as const
const BRIGHTNESS = 50

export function usePlayback() {
  const { status } = useStore()
  return useSetting<Playback>('playback.set', status.data?.playback)
}

/** Velocidad y brillo: valen para los videos de todos los monitores. */
export function PlaybackFields({ playback: { value, set, error, notSaved } }: { playback: ReturnType<typeof usePlayback> }) {
  const { t, i18n } = useTranslation()
  const { status } = useStore()
  const number = (v: number, sign?: 'exceptZero') => new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 2, signDisplay: sign }).format(v)
  const limit = Math.max(BRIGHTNESS, Math.abs(value?.brightness ?? 0))
  return (
    <section className="panel-group" aria-labelledby="panel-playback">
      <div className="panel-head">
        <h3 id="panel-playback">{t('panel.playback')}</h3>
        {value && (value.speed !== 1 || value.brightness !== 0) && (
          <button type="button" className="panel-reset" onClick={() => void set({ speed: 1, brightness: 0 })}>{t('panel.reset')}</button>
        )}
      </div>
      <p className="muted">{t('panel.playbackText')}</p>
      {value && (
        <>
          <RangeField
            label={t('panel.speed')} display={t('panel.speedValue', { speed: number(value.speed) })} disabled={!value.supported}
            min={SPEED[0]} max={Math.max(SPEED[1], value.speed)} step={.05} value={value.speed} onChange={speed => void set({ speed })}
          />
          <RangeField
            label={t('panel.brightness')} display={number(value.brightness, 'exceptZero')} disabled={!value.supported}
            min={-limit} max={limit} step={5} value={value.brightness} onChange={brightness => void set({ brightness })}
          />
          {!value.supported && <p className="is-warn">{t('panel.playbackUnsupported')}</p>}
        </>
      )}
      {status.data && !value && <p className="is-warn">{codeText(t, 'error', 'unknown_method')}</p>}
      <Trouble error={error} notSaved={notSaved} />
    </section>
  )
}

const PAUSES = ['on_fullscreen', 'on_maximized', 'on_covering', 'on_active_window', 'on_battery', 'on_lock', 'on_screen_off'] as const satisfies readonly (keyof Pauses)[]

/** Cuándo se detiene el video para ahorrar energía. */
export function PauseFields() {
  const { t } = useTranslation()
  const { status } = useStore()
  const { value, set, error, notSaved } = useSetting<Pauses>('pause.set', status.data?.pause)
  const windows = value?.windows
  const hint: Partial<Record<keyof Pauses, string | false>> = {
    on_battery: status.data?.power === 'unavailable' && t('panel.on_battery_blind'),
    on_lock: status.data?.lock === 'unavailable' && t('panel.on_lock_blind'),
    on_covering: t(windows?.covering === false ? 'panel.on_covering_blind' : windows?.covering_costs ? 'panel.on_covering_costs' : 'panel.on_covering_text'),
    on_active_window: t(windows?.active === false ? 'panel.on_active_window_blind' : 'panel.on_active_window_text'),
  }
  // Lo que este escritorio no puede, sale gris. Con un servicio anterior ni siquiera existe.
  const off: Partial<Record<keyof Pauses, boolean>> = { on_covering: windows?.covering === false, on_active_window: windows?.active === false }
  return (
    <section className="panel-group" aria-labelledby="panel-pauses">
      <h3 id="panel-pauses">{t('panel.pauses')}</h3>
      <p className="muted">{t('panel.pausesText')}</p>
      {value && PAUSES.filter(key => value[key] !== undefined).map(key => (
        <CheckField
          key={key} label={t(`panel.${key}`)} hint={hint[key] || undefined} disabled={off[key]}
          checked={!!value[key]} onChange={on => void set({ [key]: on })}
        />
      ))}
      {value?.rules && <AppRules pauses={value} onChange={rules => void set({ rules })} />}
      {status.data && !value && <p className="is-warn">{codeText(t, 'error', 'unknown_method')}</p>}
      <Trouble error={error} notSaved={notSaved} />
    </section>
  )
}

/** Por qué no se pudo, o que no quedó guardado. */
export function Trouble({ error, notSaved }: { error?: string; notSaved: boolean }) {
  const { t } = useTranslation()
  if (error) return <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>
  return notSaved ? <p className="is-warn" role="status">{t('panel.notSaved')}</p> : null
}

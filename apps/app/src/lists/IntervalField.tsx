import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Segmented } from '@mirai-shin/ui'

const UNITS = { minutes: 60, hours: 3600, days: 86400 } as const
type Unit = keyof typeof UNITS
/** Lo que acepta el servicio: de un minuto a 30 días. */
const [MIN, MAX] = [60, 30 * 86400]
const SHORTCUTS = [5 * 60, 15 * 60, 30 * 60, 3600, 86400]

/** En la unidad más grande que lo deja entero: 90 minutos, 2 horas. */
const split = (secs: number): [number, Unit] => {
  const unit: Unit = secs % UNITS.days === 0 ? 'days' : secs % UNITS.hours === 0 ? 'hours' : 'minutes'
  return [Math.max(1, Math.round(secs / UNITS[unit])), unit]
}

/** Cada cuánto cambia el fondo: libre, con atajos para lo más común. `inSlot`: dentro de cada franja del día. */
export function IntervalField({ value, inSlot, onChange }: { value: number; inSlot?: boolean; onChange: (secs: number) => void }) {
  const { t } = useTranslation()
  const [text, setText] = useState(() => String(split(value)[0]))
  const [unit, setUnit] = useState<Unit>(() => split(value)[1])
  const typed = Number(text) * UNITS[unit]
  const good = Number.isInteger(Number(text)) && typed >= MIN && typed <= MAX

  // Cambió por fuera (un atajo, otra ventana): se muestra eso, sin pisar lo que se está escribiendo.
  useEffect(() => {
    if (Number(text) * UNITS[unit] === value) return
    const [n, u] = split(value)
    setText(String(n)); setUnit(u)
  }, [value])

  const change = (n: string, u: Unit) => {
    setText(n); setUnit(u)
    const secs = Number(n) * UNITS[u]
    if (Number.isInteger(Number(n)) && secs >= MIN && secs <= MAX) onChange(secs)
  }

  return (
    <section className="panel-group" aria-labelledby="list-every">
      <h3 id="list-every">{t('lists.every')}</h3>
      {inSlot && <p className="muted list-order">{t('lists.everyInSlot')}</p>}
      <div className="interval">
        <input type="number" min={1} step={1} aria-labelledby="list-every" aria-invalid={!good} value={text} onChange={e => change(e.target.value, unit)} />
        <Segmented
          label={t('lists.unit')} value={unit} onChange={u => change(text, u)}
          options={(Object.keys(UNITS) as Unit[]).map(u => ({ value: u, label: t(`lists.${u}`) }))}
        />
      </div>
      {!good && <p className="is-warn" role="status">{t('lists.everyBad')}</p>}
      <div className="chips">
        {SHORTCUTS.map(s => {
          const [n, u] = split(s)
          return <button key={s} type="button" aria-pressed={s === value} onClick={() => { setText(String(n)); setUnit(u); onChange(s) }}>{t(`lists.short_${u}`, { count: n })}</button>
        })}
      </div>
    </section>
  )
}

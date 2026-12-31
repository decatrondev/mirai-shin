import { useEffect, useId, useState } from 'react'
import { useTranslation } from 'react-i18next'
import type { Slot } from '../types'
import { Dialog } from './Dialog'
import { NAME_MAX } from './NameDialog'
import { freeStart, hourText, MAX_SLOTS, readHour, slotName, sorted } from './slots'

/** Las franjas del día: a qué hora empieza cada una y cómo se llama. */
export function SlotsField({ slots, now, onChange }: { slots: Slot[]; now?: number | null; onChange: (slots: Slot[]) => void }) {
  const { t, i18n } = useTranslation()
  const [removing, setRemoving] = useState<Slot>()
  const change = (slot: Slot, patch: Partial<Slot>) => onChange(sorted(slots.map(s => s === slot ? { ...s, ...patch } : s)))
  const remove = (slot: Slot) => onChange(slots.filter(s => s !== slot))
  const full = slots.length >= MAX_SLOTS
  return (
    <section className="panel-group" aria-labelledby="list-slots">
      <h3 id="list-slots">{t('lists.slots')}</h3>
      <p className="muted list-order">{t('lists.slotsText')}</p>
      <ul className="slots">
        {slots.map(s => (
          <Row
            key={s.id || `new-${s.start}`} slot={s} running={s.id !== 0 && s.id === now} only={slots.length === 1}
            taken={start => slots.some(o => o !== s && o.start === start)}
            onChange={patch => change(s, patch)}
            onRemove={() => s.folders.length ? setRemoving(s) : remove(s)}
          />
        ))}
      </ul>
      <button
        type="button" className="panel-reset" aria-disabled={full}
        onClick={() => { if (!full) onChange(sorted([...slots, { id: 0, start: freeStart(slots), name: '', folders: [] }])) }}
      >{t('lists.slotAdd')}</button>
      {removing && (
        <Dialog title={t('lists.slotRemoveTitle', { name: slotName(removing, i18n.language) })} onClose={() => setRemoving(undefined)}>
          <p>{t('lists.slotRemoveText', { count: removing.folders.length })}</p>
          <div className="dialog-actions">
            <button type="button" className="ms-ghost" autoFocus onClick={() => setRemoving(undefined)}>{t('remove.cancel')}</button>
            <button type="button" className="ms-danger" onClick={() => { remove(removing); setRemoving(undefined) }}>{t('lists.slotRemoveYes')}</button>
          </div>
        </Dialog>
      )}
    </section>
  )
}

type RowProps = {
  slot: Slot; running: boolean; only: boolean
  taken: (start: number) => boolean
  onChange: (patch: Partial<Slot>) => void
  onRemove: () => void
}

/** Vale al salir del campo o con Intro: a medio escribir, «1» sería la una. */
function Row({ slot, running, only, taken, onChange, onRemove }: RowProps) {
  const { t, i18n } = useTranslation()
  const id = useId()
  const shown = hourText(slot.start, i18n.language)
  const [hour, setHour] = useState(shown)
  const [name, setName] = useState(slot.name)
  const [bad, setBad] = useState<string>()
  useEffect(() => { setHour(shown); setBad(undefined) }, [shown])
  useEffect(() => setName(slot.name), [slot.name])

  const saveHour = () => {
    const start = readHour(hour)
    const problem = start === undefined ? 'lists.slotBad' : taken(start) ? 'lists.slotTaken' : undefined
    setBad(problem)
    if (problem || start === undefined) return
    setHour(hourText(start, i18n.language))
    if (start !== slot.start) onChange({ start })
  }
  const saveName = () => { setName(name.trim()); if (name.trim() !== slot.name) onChange({ name: name.trim() }) }
  const enter = (save: () => void) => (e: React.KeyboardEvent) => { if (e.key === 'Enter') save() }
  const label = slotName(slot, i18n.language)
  return (
    <li data-now={running || undefined}>
      <input
        type="text" className="slot-hour" aria-label={t('lists.slotStart', { name: label })} aria-invalid={bad !== undefined} aria-describedby={bad && id}
        value={hour} onChange={e => setHour(e.target.value)} onBlur={saveHour} onKeyDown={enter(saveHour)}
      />
      <input
        type="text" aria-label={t('lists.slotName', { hour: shown })} placeholder={t('lists.slotNoName')} maxLength={NAME_MAX}
        value={name} onChange={e => setName(e.target.value)} onBlur={saveName} onKeyDown={enter(saveName)}
      />
      <button type="button" aria-disabled={only} aria-label={t('lists.slotRemove', { name: label })} title={t(only ? 'lists.slotOnly' : 'lists.slotRemove', { name: label })} onClick={() => { if (!only) onRemove() }}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" /></svg>
      </button>
      {bad && <p id={id} className="is-warn" role="status">{t(bad)}</p>}
    </li>
  )
}

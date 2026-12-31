import type { Playlist, Slot } from '../types'

export const MAX_SLOTS = 24
const DAY = 24 * 60

/** La hora de un minuto del día, en 12 o 24 horas según el idioma. */
export const hourText = (minute: number, language: string) =>
  new Intl.DateTimeFormat(language, { hour: 'numeric', minute: '2-digit' }).format(new Date(2026, 0, 15, 0, minute)).replace(/\s/g, ' ')

/** Lo que se escribió como hora: «18:30», «6», «6:30 pm». `undefined` si no se entiende. */
export function readHour(text: string): number | undefined {
  const [, h, m = '0', half] = /^\s*(\d{1,2})(?:[:.](\d{2}))?\s*(?:([ap])\.?\s*m?\.?)?\s*$/i.exec(text) ?? []
  if (h === undefined) return undefined
  const [hour, minute] = [Number(h), Number(m)]
  if (minute > 59 || hour > 23 || (half && (hour < 1 || hour > 12))) return undefined
  return (half ? hour % 12 + (half.toLowerCase() === 'p' ? 12 : 0) : hour) * 60 + minute
}

/** De qué hora a qué hora va una franja: termina donde empieza la siguiente. */
export function spanText(slots: Slot[], slot: Slot, language: string) {
  const next = slots[(slots.indexOf(slot) + 1) % slots.length]
  return `${hourText(slot.start, language)} – ${hourText(next.start, language)}`
}

/** Cómo se llama: su nombre, o la hora si no tiene. */
export const slotName = (slot: Slot, language: string) => slot.name || hourText(slot.start, language)

/** Dónde empieza una franja nueva: a la mitad de la más larga, en punto si se puede. */
export function freeStart(slots: Slot[]) {
  let [from, most] = [0, 0]
  slots.forEach((s, i) => {
    const long = (slots[(i + 1) % slots.length].start - s.start + DAY) % DAY || DAY
    if (long > most) [from, most] = [s.start, long]
  })
  const middle = from + Math.floor(most / 2)
  const round = Math.round(middle / 60) * 60
  return (round > from && round < from + most ? round : middle) % DAY
}

export const sorted = (slots: Slot[]) => [...slots].sort((a, b) => a.start - b.start)

/** Los fondos con los que empezaría la lista: los de la franja de ahora, o los de la última que tenga. */
export function startsWith(list: Playlist, usable: (folder: string) => boolean): string[] {
  if (!list.by_hour || !list.slots?.length) return list.folders.filter(usable)
  const now = list.slots.findIndex(s => s.id === list.slot_now) + 1 || 1
  const back = [...list.slots.slice(now), ...list.slots.slice(0, now)].reverse()
  return back.map(s => s.folders.filter(usable)).find(f => f.length) ?? []
}

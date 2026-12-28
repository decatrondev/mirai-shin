import type { Mode, Output, Place } from '../types'

export type Arranged = {
  boxes: Place[]
  width: number
  height: number
  /** Es la posición de verdad; si no, van en fila. */
  real: boolean
}

const over = (a: Place, b: Place) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height

/**
 * Dónde dibujar cada monitor. Si el sistema no dice dónde está alguno, o están duplicados
 * (uno encima de otro), van en fila, parados a la misma altura.
 */
export function arrange(outputs: Output[]): Arranged {
  const places = outputs.flatMap(o => o.place && o.place.width > 0 && o.place.height > 0 ? [o.place] : [])
  const real = places.length === outputs.length && !places.some((a, i) => places.some((b, j) => i < j && over(a, b)))
  if (real) {
    const [left, top] = [Math.min(...places.map(p => p.x)), Math.min(...places.map(p => p.y))]
    return {
      real,
      boxes: places.map(p => ({ ...p, x: p.x - left, y: p.y - top })),
      width: Math.max(...places.map(p => p.x + p.width)) - left,
      height: Math.max(...places.map(p => p.y + p.height)) - top,
    }
  }
  const sizes = outputs.map(o => ({ width: o.width || 16, height: o.height || 9 }))
  const height = Math.max(...sizes.map(s => s.height))
  let width = 0
  const boxes = sizes.map(s => {
    const box = { ...s, x: width, y: height - s.height }
    width += s.width
    return box
  })
  return { boxes, width, height, real: outputs.length < 2 }
}

/** Cómo se acomoda el fondo en esos monitores; si no coinciden, el de siempre. */
export function modeOf(outputs: Output[]): Mode {
  const mode = outputs[0]?.mode
  return mode && outputs.every(o => o.mode === mode) ? mode : 'fill'
}

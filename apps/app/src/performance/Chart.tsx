import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { GAP_MS, KEEP_MS, type Sample } from './history'

/**
 * Una línea con los últimos 10 minutos. Donde no se midió queda un hueco.
 *
 * Es un lienzo que dibuja el procesador (`willReadFrequently`): en WebView2, cambiar un SVG cada 2 segundos gastaba más CPU.
 */
export function Chart({ samples, pick, floor, label }: { samples: Sample[]; pick: (s: Sample) => number | null; floor: number; label: string }) {
  const { t } = useTranslation()
  const canvas = useRef<HTMLCanvasElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })

  useEffect(() => {
    const el = canvas.current!
    const seen = new ResizeObserver(() => setSize({ width: el.clientWidth, height: el.clientHeight }))
    seen.observe(el)
    return () => seen.disconnect()
  }, [])

  // Sin lista: cada cifra nueva vuelve a dibujar, y solo entonces.
  useEffect(() => {
    const el = canvas.current!, { width, height } = size, scale = devicePixelRatio
    const pen = el.getContext('2d', { willReadFrequently: true })
    if (!pen || !width) return
    el.width = Math.round(width * scale)
    el.height = Math.round(height * scale)
    pen.scale(scale, scale)
    pen.strokeStyle = getComputedStyle(el).color
    pen.lineWidth = 1.5
    pen.lineCap = pen.lineJoin = 'round'
    const end = samples.at(-1)?.at ?? 0
    const points = samples.map(s => ({ at: s.at, value: pick(s) }))
    // El tope nunca baja de `floor`: así 0,1 % no parece una montaña.
    const top = Math.max(floor, ...points.map(p => (p.value ?? 0) * 1.15))
    let last = 0
    pen.beginPath()
    for (const { at, value } of points) {
      if (value === null) { last = 0; continue }
      const x = (width - 2) * (1 - (end - at) / KEEP_MS), y = height - 2 - value / top * (height - 4)
      // Una cifra suelta también se ve: un punto.
      if (!last || at - last > GAP_MS) { pen.moveTo(x, y); pen.lineTo(x + .01, y) } else pen.lineTo(x, y)
      last = at
    }
    pen.stroke()
  })

  return (
    <figure className="chart">
      <canvas ref={canvas} role="img" aria-label={label} />
      <figcaption aria-hidden="true"><span>{t('performance.ago')}</span><span>{t('performance.nowMark')}</span></figcaption>
    </figure>
  )
}

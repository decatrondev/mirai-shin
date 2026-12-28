import type { ReactNode } from 'react'

type Props = {
  /** Tamaño del monitor: el dibujo conserva su forma (ancho, ultra ancho o vertical). */
  width: number
  height: number
  /** Alto en `rem` de un monitor de 1440 px de alto; los demás salen a escala. */
  scale?: number
  /** En vez de a escala, lo más grande que entre en este ancho y alto (en `rem`). */
  within?: [number, number]
  off?: boolean
  children?: ReactNode
}

/** Un monitor dibujado a escala, con su pie. */
export function Screen({ width, height, scale = 9, within, off, children }: Props) {
  const h = within ? Math.min(within[1], (within[0] * height) / width) : (scale * height) / 1440
  // Ancho y alto fijos: con `aspect-ratio`, WebKitGTK calcula mal el ancho del marco.
  return (
    <div className="ms-screen" data-off={off || undefined}>
      <div className="ms-screen-bezel">
        <div className="ms-screen-view" style={{ width: `${(h * width) / height}rem`, height: `${h}rem` }}>{children}</div>
      </div>
      <i className="ms-screen-neck" /><i className="ms-screen-foot" />
    </div>
  )
}

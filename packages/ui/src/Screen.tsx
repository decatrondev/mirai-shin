import type { ReactNode } from 'react'

type Props = {
  /** Tamaño del monitor: el dibujo conserva su forma (ancho, ultra ancho o vertical). */
  width: number
  height: number
  /** Alto en `rem` de un monitor de 1440 px de alto; los demás salen a escala. */
  scale?: number
  off?: boolean
  children?: ReactNode
}

/** Un monitor dibujado a escala, con su pie. */
export function Screen({ width, height, scale = 9, off, children }: Props) {
  const h = (scale * height) / 1440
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

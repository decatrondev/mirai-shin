import type { Mode, Output, Thumbnail } from '../types'

type Props = {
  thumb: Thumbnail | undefined
  output?: Output
  mode?: Mode | null
  /** Es el fondo que ese monitor muestra ahora: si usa una copia más chica, se ve a ese tamaño. */
  shown?: boolean
}

/** La miniatura, acomodada como queda en ese monitor. Llena el espacio donde se ponga. */
export function FitImage({ thumb, output, mode, shown }: Props) {
  if (!thumb?.jpeg) return null
  const [w, h] = [output?.pixel_width || output?.width, output?.pixel_height || output?.height]
  const [long = 0, short = 0] = shown && output?.copy ? output.copy.split('x').map(Number).sort((a, b) => b - a) : []
  let style
  // Al centro va a su tamaño real: lo que sobra se corta y lo que falta queda vacío.
  if (mode === 'center' && thumb.width && thumb.height && w && h) {
    const less = long && short ? Math.min(1, long / Math.max(thumb.width, thumb.height), short / Math.min(thumb.width, thumb.height)) : 1
    const [x, y] = [100 * less * thumb.width / w, 100 * less * thumb.height / h]
    style = { width: `${x}%`, height: `${y}%`, left: `${50 - x / 2}%`, top: `${50 - y / 2}%` }
  }
  return <img className="fit-image" data-mode={mode ?? 'fill'} style={style} src={`data:image/jpeg;base64,${thumb.jpeg}`} alt="" draggable={false} />
}

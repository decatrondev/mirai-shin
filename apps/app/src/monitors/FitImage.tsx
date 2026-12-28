import type { Mode, Output, Thumbnail } from '../types'

type Props = { thumb: Thumbnail | undefined; output?: Output; mode?: Mode | null }

/** La miniatura, acomodada como queda en ese monitor. Llena el espacio donde se ponga. */
export function FitImage({ thumb, output, mode }: Props) {
  if (!thumb?.jpeg) return null
  // Al centro va a su tamaño real: lo que sobra se corta y lo que falta queda vacío.
  const [w, h] = [output?.pixel_width || output?.width, output?.pixel_height || output?.height]
  const style = mode === 'center' && thumb.width && thumb.height && w && h
    ? { width: `${100 * thumb.width / w}%`, height: `${100 * thumb.height / h}%`, left: `${50 - 50 * thumb.width / w}%`, top: `${50 - 50 * thumb.height / h}%` } : undefined
  return <img className="fit-image" data-mode={mode ?? 'fill'} style={style} src={`data:image/jpeg;base64,${thumb.jpeg}`} alt="" draggable={false} />
}

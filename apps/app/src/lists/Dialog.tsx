import { useEffect, useRef, type ReactNode } from 'react'

type Props = { title: string; onClose: () => void; busy?: boolean; wide?: boolean; children: ReactNode }

/** Un diálogo del sistema de la app: se cierra con Escape, salvo que esté guardando. */
export function Dialog({ title, onClose, busy, wide, children }: Props) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => { ref.current?.showModal() }, [])
  return (
    <dialog ref={ref} className="dialog" data-wide={wide || undefined} aria-label={title} onClose={onClose} onCancel={e => { if (busy) e.preventDefault() }}>
      <h2 className="wrap">{title}</h2>
      {children}
    </dialog>
  )
}

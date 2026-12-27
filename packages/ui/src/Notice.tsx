import type { ReactNode } from 'react'

type Props = {
  title: string
  children: ReactNode
  /** Botones para resolverlo. */
  actions?: ReactNode
  /** Dibujo de arriba (por ejemplo, el logo). */
  art?: ReactNode
  /** Se anuncia a los lectores de pantalla cuando aparece. */
  live?: boolean
}

/** Un estado que ocupa la sección: vacío, apagado o «todavía no». Dice qué pasa y qué hacer. */
export function Notice({ title, children, actions, art, live }: Props) {
  return (
    <div className="ms-notice" role={live ? 'status' : undefined}>
      {art}
      <h2>{title}</h2>
      <div className="ms-notice-text">{children}</div>
      {actions && <div className="ms-notice-actions">{actions}</div>}
    </div>
  )
}

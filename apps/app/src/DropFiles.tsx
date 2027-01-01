import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useStore } from './store'

/** Arrastrar archivos o carpetas a cualquier parte de la ventana los importa. */
export function DropFiles({ onDrop }: { onDrop: () => void }) {
  const { t } = useTranslation()
  const { backend, daemon, imports: { drop } } = useStore()
  const [over, setOver] = useState(false)
  const on = daemon.state === 'on'
  useEffect(() => backend.onFiles(({ state, paths }) => {
    setOver(state === 'over')
    if (state !== 'drop') return
    onDrop()
    if (on) drop(paths)
  }), [backend, on, drop, onDrop])

  if (!over) return null
  return (
    <div className="drop" role="status">
      <div>
        <b>{t(on ? 'import.dropTitle' : 'import.dropOffTitle')}</b>
        <span>{t(on ? 'import.dropText' : 'import.dropOffText')}</span>
      </div>
    </div>
  )
}

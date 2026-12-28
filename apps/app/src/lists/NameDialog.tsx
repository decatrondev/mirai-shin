import { useId, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { codeText } from '../text'
import { Dialog } from './Dialog'

/** El mismo largo que acepta el servicio. */
export const NAME_MAX = 60

type Props = { title: string; name?: string; confirm: string; onSave: (name: string) => Promise<void>; onClose: () => void }

export function NameDialog({ title, name = '', confirm, onSave, onClose }: Props) {
  const { t } = useTranslation()
  const id = useId()
  const [text, setText] = useState(name)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const save = async () => {
    setBusy(true)
    setError(undefined)
    try {
      await onSave(text.trim())
      onClose()
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }
  return (
    <Dialog title={title} busy={busy} onClose={onClose}>
      <form onSubmit={e => { e.preventDefault(); void save() }}>
        <label className="text-field" htmlFor={id}>
          {t('lists.name')}
          <input id={id} type="text" autoFocus maxLength={NAME_MAX} placeholder={t('lists.nameExample')} value={text} onChange={e => setText(e.target.value)} />
        </label>
        {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
        <div className="dialog-actions">
          <button type="button" className="ms-ghost" disabled={busy} onClick={onClose}>{t('remove.cancel')}</button>
          <button type="submit" className="ms-action" disabled={busy || !text.trim()}>{confirm}</button>
        </div>
      </form>
    </Dialog>
  )
}

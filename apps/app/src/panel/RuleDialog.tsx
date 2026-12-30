import { useCallback, useEffect, useId, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Segmented } from '@mirai-shin/ui'
import { Dialog } from '../lists/Dialog'
import { useStore } from '../store'
import { codeText } from '../text'
import type { AppRule } from '../types'

type App = { app: string; name: string }
type Props = { rule?: AppRule; hiddenCounts: boolean; onSave: (rule: AppRule) => void; onClose: () => void }

const NEW = { when: 'open', action: 'pause', place: 'all', on: true } as const

/** Un nombre que comparten varios programas: la regla valdría para todos. */
const shared = (app: string) => {
  const id = app.toLowerCase()
  return id === 'steam_proton' ? 'proton' : id === 'gamescope' ? 'gamescope' : /^javaw?(\.exe)?$/.test(id) ? 'java' : null
}

/** Agregar o cambiar una regla. Las apps abiertas se piden al abrirlo y no se guardan. */
export function RuleDialog({ rule, hiddenCounts, onSave, onClose }: Props) {
  const { t } = useTranslation()
  const { backend, status } = useStore()
  const id = useId()
  const windows = status.data?.desktop === 'Windows'
  const [app, setApp] = useState<App | undefined>(rule)
  const [how, setHow] = useState({ when: rule?.when ?? NEW.when, action: rule?.action ?? NEW.action, place: rule?.place ?? NEW.place })
  const [open, setOpen] = useState<App[]>()
  const [error, setError] = useState<string>()
  const [typed, setTyped] = useState('')

  const read = useCallback(async () => {
    setError(undefined)
    setOpen(undefined)
    try {
      setOpen((await backend.call<{ items: App[] }>('apps.list')).items)
    } catch (e) {
      setOpen([])
      setError(String(e))
    }
  }, [backend])
  useEffect(() => { if (!rule) void read() }, [rule, read])

  const browse = async () => {
    const path = await backend.pickProgram(t('rules.programs'))
    const file = path?.split(/[\\/]/).pop()
    if (file) { setApp({ app: file, name: file.replace(/\.exe$/i, '') }); setTyped('') }
  }
  const write = (text: string) => {
    setTyped(text)
    const name = text.trim()
    setApp(name ? { app: name, name } : undefined)
  }
  // Lo elegido buscando no está entre las abiertas: se muestra igual.
  const listed = open?.some(o => o.app === app?.app)
  const warning = app && shared(app.app)

  return (
    <Dialog title={rule ? t('rules.editOf', { name: rule.name }) : t('rules.addTitle')} onClose={onClose}>
      <form className="rule-form" onSubmit={e => { e.preventDefault(); if (app) { onSave({ ...NEW, ...rule, ...app, ...how }); onClose() } }}>
        {!rule && (
          <fieldset className="rule-apps">
            <legend>{t('rules.which')}</legend>
            {!open && <p role="status">{t('rules.reading')}</p>}
            {error && <p className="is-warn" role="alert">{codeText(t, 'error', error)}</p>}
            {open && !error && open.length === 0 && <p>{t('rules.noneOpen')}</p>}
            {open && open.length > 0 && (
              <div className="rule-list">
                {open.map(o => (
                  <label key={o.app}>
                    <input type="radio" name={id} checked={!typed && o.app === app?.app} onChange={() => { setApp(o); setTyped('') }} />
                    <span>{o.name}{o.name !== o.app && <small>{o.app}</small>}</span>
                  </label>
                ))}
              </div>
            )}
            <div className="list-actions">
              {open && <button type="button" className="panel-reset" onClick={() => void read()}>{t('rules.again')}</button>}
              {windows && <button type="button" className="panel-reset" onClick={() => void browse()}>{t('rules.browse')}</button>}
            </div>
            {windows && app && open && !listed && <p role="status">{t('rules.chosen', { app: app.app })}</p>}
            {!windows && (
              <label className="text-field">
                {t('rules.type')}
                <input type="text" maxLength={200} spellCheck={false} placeholder="org.kde.kate" value={typed} onChange={e => write(e.target.value)} />
              </label>
            )}
          </fieldset>
        )}
        {warning && <p className="is-warn" role="status">{t(`rules.shared_${warning}`)}</p>}
        <Segmented label={t('rules.when')} value={how.when} onChange={when => setHow({ ...how, when })} options={[{ value: 'open', label: t('rules.when_open') }, { value: 'front', label: t('rules.when_front') }]} />
        <p>{t(how.when === 'open' ? 'rules.openText' : 'rules.frontText')}</p>
        <Segmented label={t('rules.action')} value={how.action} onChange={action => setHow({ ...how, action })} options={[{ value: 'pause', label: t('rules.action_pause') }, { value: 'light', label: t('rules.action_light') }]} />
        {how.action === 'light' && <p>{t('rules.lightText')}</p>}
        <Segmented label={t('rules.place')} value={how.place} onChange={place => setHow({ ...how, place })} options={[{ value: 'all', label: t('rules.place_all') }, { value: 'app', label: t('rules.place_app') }]} />
        {how.place === 'app' && <p className={hiddenCounts ? 'is-warn' : undefined}>{t(hiddenCounts ? 'rules.hiddenCounts' : 'rules.placeText')}</p>}
        <div className="dialog-actions">
          <button type="button" className="ms-ghost" onClick={onClose}>{t('remove.cancel')}</button>
          <button type="submit" className="ms-action" disabled={!app}>{t(rule ? 'lists.save' : 'rules.add')}</button>
        </div>
      </form>
    </Dialog>
  )
}

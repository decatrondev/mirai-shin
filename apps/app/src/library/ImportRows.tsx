import { useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { running } from '../imports'
import { useStore } from '../store'
import { codeText } from '../text'

/** Una fila para lo que se copia, una para lo que terminó y una para lo que falló: no tapan la grilla. */
export function ImportRows() {
  const { imports: { list, failures, looking } } = useStore()
  const going = list.filter(running)
  const ended = list.filter(i => !running(i))
  if (going.length + ended.length + failures.length === 0 && !looking) return null
  return (
    <ul className="imports" role="status">
      {looking && <Looking />}
      {going.length > 0 && <Going />}
      {ended.length > 0 && <Ended />}
      {failures.length > 0 && <Failures />}
    </ul>
  )
}

function Looking() {
  const { t } = useTranslation()
  return <Row state="waiting" title={t('folder.looking')} />
}

function Going() {
  const { t } = useTranslation()
  const { imports: { list, cancel } } = useStore()
  const [asked, setAsked] = useState(false)
  const going = list.filter(running)
  const now = going.find(i => i.state === 'copying') ?? going[0]
  const total = going.reduce((n, i) => n + (i.total ?? 1), 0)
  const finished = going.reduce((n, i) => n + (i.finished ?? 0), 0)
  const percent = Math.floor(going.reduce((n, i) => n + i.percent * (i.total ?? 1), 0) / total)
  const title = total > 1 ? t('import.copyingMany', { n: Math.min(finished + 1, total), total })
    : now.state === 'waiting' ? t('import.waiting', { title: now.title }) : t('import.copying', { title: now.title, percent })
  return (
    <Row
      state="copying" title={title}
      action={<button type="button" className="ms-ghost" disabled={asked} onClick={() => { setAsked(true); cancel() }}>{t(asked ? 'import.cancelling' : 'import.cancel')}</button>}
    >
      {total > 1 && <p className="wrap">{now.title}</p>}
      <progress max={100} value={percent} aria-label={title} />
    </Row>
  )
}

function Ended() {
  const { t } = useTranslation()
  const { imports: { list, dismiss } } = useStore()
  const ended = list.filter(i => !running(i))
  const added = ended.reduce((n, i) => n + (i.folders?.length ?? 1), 0)
  const known = ended.reduce((n, i) => n + (i.known ?? 0), 0)
  const cancelled = ended.some(i => i.state === 'cancelled')
  const one = ended.length === 1 && (ended[0].total ?? 1) === 1 ? ended[0].title : undefined
  const text = [
    added > 0 && (one ? t('import.done', { title: one }) : t('import.doneMany', { count: added })),
    known > 0 && (one ? t('import.known', { title: one }) : t('import.knownMany', { count: known })),
  ].filter(Boolean)
  const [title, ...rest] = cancelled ? [t('import.cancelled'), ...text] : text
  return (
    <Row state="done" title={title} action={<button type="button" className="ms-ghost" onClick={() => ended.forEach(i => dismiss(i.job))}>{t('import.close')}</button>}>
      {rest.map(line => <p key={String(line)} className="wrap">{line}</p>)}
    </Row>
  )
}

function Failures() {
  const { t } = useTranslation()
  const { imports: { failures, clearFailures } } = useStore()
  const [open, setOpen] = useState(false)
  const close = <button type="button" className="ms-ghost" onClick={clearFailures}>{t('import.close')}</button>
  const name = (f: typeof failures[number]) => f.more ? t('import.failedMore', { title: f.title, count: f.more }) : t('import.failed', { title: f.title })
  if (failures.length === 1) {
    return <Row state="failed" title={name(failures[0])} action={close}><p>{codeText(t, 'error', failures[0].problem)}</p></Row>
  }
  return (
    <Row
      state="failed" title={t('import.failedMany', { count: failures.length + failures.reduce((n, f) => n + (f.more ?? 0), 0) })}
      action={<><button type="button" className="ms-ghost" aria-expanded={open} onClick={() => setOpen(!open)}>{t(open ? 'import.hide' : 'import.show')}</button>{close}</>}
    >
      {open && (
        <ul className="import-failures">
          {failures.map((f, n) => <li key={n}><b className="wrap">{f.more ? name(f) : f.title}</b><p>{codeText(t, 'error', f.problem)}</p></li>)}
        </ul>
      )}
    </Row>
  )
}

function Row({ state, title, action, children }: { state: string; title: ReactNode; action?: ReactNode; children?: ReactNode }) {
  return (
    <li data-state={state}>
      <div><b className="wrap">{title}</b>{children}</div>
      {action && <span className="imports-actions">{action}</span>}
    </li>
  )
}

import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import docs from '../docs.json'
import { useStore } from './store'
import type { Section } from './types'

type Item = { title: string; text: string }

/** La guía de una sección: pasos, ejemplos, avisos y su documentación. Se lee también con el servicio apagado.
    Sus textos están en `guide.*` y sus direcciones, en `docs.json`. */
export function Guide({ section }: { section: Section }) {
  const { t, i18n } = useTranslation()
  const { backend } = useStore()
  const [failed, setFailed] = useState(false)
  const language = i18n.resolvedLanguage === 'en' ? 'en' : 'es'
  const list = <T,>(name: string) => t(`guide.${section}.${name}`, { returnObjects: true }) as T[]
  const open = () => {
    setFailed(false)
    backend.openDocs(section, language).catch(() => setFailed(true))
  }

  return (
    <article className="guide" id="guide" aria-label={t('guide.open')}>
      <p className="guide-lead">{t(`guide.${section}.lead`)}</p>
      {/* Explorar todavía no hace nada: solo se dice eso. */}
      {section !== 'explore' && (
        <>
          <ol className="guide-steps">
            {list<Item>('steps').map(s => <li key={s.title}><b>{s.title}</b><p>{s.text}</p></li>)}
          </ol>
          <div className="guide-more">
            <h2>{t('guide.examples')}</h2>
            {list<Item>('examples').map(e => <div key={e.title}><b>{e.title}</b><p>{e.text}</p></div>)}
            <h2>{t('guide.notes')}</h2>
            <ul>{list<string>('notes').map(n => <li key={n}>{n}</li>)}</ul>
          </div>
        </>
      )}
      <footer>
        <button type="button" className="ms-ghost" onClick={open}>{t('guide.docs')}</button>
        <p className="muted">{t('guide.docsText')}</p>
        {failed && <p className="is-bad" role="alert">{t('guide.docsFailed')} <span className="wrap">{docs.base + docs[language][section]}</span></p>}
      </footer>
    </article>
  )
}

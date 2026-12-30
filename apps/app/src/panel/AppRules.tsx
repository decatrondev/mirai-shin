import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { CheckField } from '@mirai-shin/ui'
import { codeText } from '../text'
import type { AppRule, Pauses } from '../types'
import { RuleDialog } from './RuleDialog'

type Props = { pauses: Pauses; onChange: (rules: AppRule[]) => void }

/** Pausar, o pasar a la copia liviana, cuando una app elegida está abierta o al frente. */
export function AppRules({ pauses, onChange }: Props) {
  const { t } = useTranslation()
  const [editing, setEditing] = useState<number | 'new'>()
  const { rules = [], windows } = pauses
  const problem = windows?.rules_problem
  const change = (i: number, rule?: AppRule) => onChange(rules.flatMap((r, n) => n !== i ? [r] : rule ? [rule] : []))
  // Con la primera que valga alcanza: el estado de la copia es el mismo para todas.
  const light = rules.some(r => r.on && r.action === 'light') ? windows?.light : null
  return (
    <div className="rules" role="group" aria-labelledby="panel-rules">
      <h4 id="panel-rules">{t('rules.title')}</h4>
      <p className="muted">{t('rules.text')}</p>
      {rules.length > 0 && (
        <ul>
          {rules.map((r, i) => (
            <li key={`${i}-${r.app}`}>
              <CheckField label={r.name} hint={t('rules.summary', { when: t(`rules.when_${r.when}`), action: t(`rules.action_${r.action}`), place: t(`rules.place_${r.place}`) })} checked={r.on} onChange={on => change(i, { ...r, on })} />
              <div className="list-actions">
                <button type="button" className="panel-reset" aria-label={t('rules.editOf', { name: r.name })} onClick={() => setEditing(i)}>{t('rules.edit')}</button>
                <button type="button" className="panel-reset" aria-label={t('rules.removeOf', { name: r.name })} onClick={() => change(i)}>{t('rules.remove')}</button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {light && <p className={light === 'making' ? 'muted' : 'is-warn'} role="status">{t([`rules.light_${light}`, 'rules.light_other'], { code: light })}</p>}
      {problem && <p className="is-warn">{codeText(t, 'error', problem)}</p>}
      <div><button type="button" className="ms-ghost" disabled={!!problem} onClick={() => setEditing('new')}>{t('rules.add')}</button></div>
      {editing !== undefined && (
        <RuleDialog
          rule={editing === 'new' ? undefined : rules[editing]} hiddenCounts={!!windows?.hidden_counts} onClose={() => setEditing(undefined)}
          onSave={rule => editing === 'new' ? onChange([...rules, rule]) : change(editing, rule)}
        />
      )}
    </div>
  )
}

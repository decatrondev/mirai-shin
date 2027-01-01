import { useLayoutEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

type Props = { tags: [string, number][]; picked: string[]; onPick: (tags: string[]) => void }

/** Las etiquetas para filtrar, en un renglón. Si no entran todas, un botón muestra el resto. */
export function TagBar({ tags, picked, onPick }: Props) {
  const { t } = useTranslation()
  const ref = useRef<HTMLDivElement>(null)
  const [open, setOpen] = useState(false)
  const [more, setMore] = useState(false)
  /** Las elegidas al cerrar van primero: nunca queda un filtro puesto que no se ve. */
  const [front, setFront] = useState<string[]>([])
  const names = tags.map(([tag]) => tag).join('\n')

  useLayoutEffect(() => {
    const box = ref.current
    if (!box) return
    const look = () => {
      const all = [...box.children] as HTMLElement[]
      setMore(all.length > 1 && all[all.length - 1].offsetTop > all[0].offsetTop)
    }
    look()
    const watch = new ResizeObserver(look)
    watch.observe(box)
    return () => watch.disconnect()
  }, [names, front])

  const sorted = open ? tags : [...tags].sort((a, b) => +front.includes(b[0]) - +front.includes(a[0]))
  const toggle = (tag: string) => onPick(picked.includes(tag) ? picked.filter(p => p !== tag) : [...picked, tag])
  return (
    <div className="tag-bar" data-open={open || undefined}>
      <div ref={ref} role="group" aria-label={t('marks.filter')}>
        {sorted.map(([tag, count]) => (
          <button key={tag} type="button" className="tag" aria-pressed={picked.includes(tag)} onClick={() => toggle(tag)}>
            {tag} <small>{count}</small>
          </button>
        ))}
      </div>
      {(more || open) && (
        <button type="button" className="tag-more" aria-expanded={open} onClick={() => { setFront(picked); setOpen(!open) }}>
          {t(open ? 'marks.less' : 'marks.all')}
        </button>
      )}
    </div>
  )
}

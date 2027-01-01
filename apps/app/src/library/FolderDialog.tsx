import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { CheckField } from '@mirai-shin/ui'
import type { FolderAsk } from '../imports'
import { Dialog } from '../lists/Dialog'
import { useStore } from '../store'
import { codeText, weight } from '../text'
import type { FolderLook, LookGroup, LookResult } from '../types'

const NOTHING: LookGroup = { images: 0, videos: 0, bytes: 0, known: 0, unsupported: 0, ready: 0, too_many: false }

/** Qué hay en una carpeta, antes de copiar nada. */
export function FolderDialog({ ask, onClose, onAdded }: { ask: FolderAsk; onClose: () => void; onAdded: () => void }) {
  const { t, i18n } = useTranslation()
  const { backend, imports: { addFolder } } = useStore()
  const [look, setLook] = useState<FolderLook | undefined>(ask.look)
  const [below, setBelow] = useState(false)
  const [tag, setTag] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()

  useEffect(() => {
    if (ask.look) return
    let here = true
    backend.call<LookResult>('library.look', { paths: [ask.path] }).then(
      r => { if (here) { if (r.first) setLook(r.first); else setError('import_not_found') } },
      e => { if (here) setError(String(e)) },
    )
    return () => { here = false }
  }, [backend, ask])

  const name = look?.name || ask.path.split(/[\\/]/).filter(Boolean).pop() || ask.path
  const here = look?.here ?? NOTHING
  const extra = below && look ? look.below : NOTHING
  const sum = (k: 'images' | 'videos' | 'bytes' | 'known' | 'unsupported') => here[k] + extra[k]
  const fresh = sum('images') + sum('videos')
  const known = sum('known')
  const size = (n: number) => weight(n, i18n.language)
  const kinds = new Intl.ListFormat(i18n.language).format([
    ...(sum('images') ? [t('folder.images', { count: sum('images') })] : []),
    ...(sum('videos') ? [t('folder.videos', { count: sum('videos') })] : []),
  ])
  // Las subcarpetas que ya son un fondo se cuentan siempre: se ven al mirar, se copien o no las demás.
  const ready = look ? here.ready + look.below.ready : 0
  const tooBig = look?.free != null && sum('bytes') > look.free
  const onlyTag = fresh === 0 && known > 0 && tag
  const more = look ? look.below.images + look.below.videos : 0
  const offerBelow = look && !here.too_many && (more > 0 || look.below.known > 0 || look.below.too_many)

  const go = async () => {
    setBusy(true)
    setError(undefined)
    try {
      await addFolder(ask.path, below, tag ? look?.tag ?? null : null)
      onAdded()
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }

  return (
    <Dialog title={t('folder.title', { name })} onClose={onClose} busy={busy}>
      {!look && !error && <p role="status">{t('folder.looking')}</p>}
      {look && here.too_many && <p className="is-warn">{t('folder.tooMany', { count: look.limit })}</p>}
      {look && !here.too_many && (
        <div className="folder-look" role="status">
          <p className="folder-new">{fresh > 0 ? t('folder.found', { count: fresh, kinds, size: size(sum('bytes')) }) : t('folder.none')}</p>
          {known > 0 && <p>{t('folder.known', { count: known })}</p>}
          {sum('unsupported') > 0 && <p>{t('folder.unsupported', { count: sum('unsupported') })}</p>}
          {ready > 0 && <p>{t('folder.ready', { count: ready })}</p>}
          {tooBig && <p className="is-bad">{t('folder.noSpace', { size: size(sum('bytes')), free: size(look.free ?? 0) })}</p>}
        </div>
      )}
      {(offerBelow || (look?.tag && fresh + known + more > 0)) && (
        <div className="list-checks">
          {offerBelow && (
            <CheckField
              label={t('folder.below')} checked={below} disabled={busy || look.below.too_many} onChange={setBelow}
              hint={look.below.too_many ? t('folder.belowTooMany', { count: look.limit }) : more > 0 ? t('folder.belowMore', { count: more }) : t('folder.belowKnown')}
            />
          )}
          {look?.tag && (
            <CheckField
              label={t('folder.tag', { tag: look.tag })} checked={tag} disabled={busy} onChange={setTag}
              hint={known > 0 ? t('folder.tagKnown') : undefined}
            />
          )}
        </div>
      )}
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      <div className="dialog-actions">
        <button type="button" className="ms-ghost" disabled={busy} onClick={onClose}>{t('remove.cancel')}</button>
        <button type="button" className="ms-action" disabled={busy || !look || here.too_many || tooBig || (fresh === 0 && !onlyTag)} onClick={() => void go()}>
          {onlyTag ? t('folder.onlyTag') : fresh > 0 ? t('folder.go', { count: fresh }) : t('folder.goNone')}
        </button>
      </div>
    </Dialog>
  )
}

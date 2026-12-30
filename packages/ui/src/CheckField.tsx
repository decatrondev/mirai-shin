import { useId } from 'react'

type Props = {
  label: string
  checked: boolean
  onChange: (checked: boolean) => void
  /** Una aclaración corta debajo. */
  hint?: string
  disabled?: boolean
}

export function CheckField({ label, checked, onChange, hint, disabled }: Props) {
  const id = useId()
  return (
    <label className="ms-check" data-off={disabled || undefined} htmlFor={id}>
      <input id={id} type="checkbox" checked={checked} disabled={disabled} onChange={e => onChange(e.target.checked)} />
      <span>{label}{hint && <small>{hint}</small>}</span>
    </label>
  )
}

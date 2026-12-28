import { useId } from 'react'

type Props = {
  label: string
  checked: boolean
  onChange: (checked: boolean) => void
  /** Una aclaración corta debajo. */
  hint?: string
}

export function CheckField({ label, checked, onChange, hint }: Props) {
  const id = useId()
  return (
    <label className="ms-check" htmlFor={id}>
      <input id={id} type="checkbox" checked={checked} onChange={e => onChange(e.target.checked)} />
      <span>{label}{hint && <small>{hint}</small>}</span>
    </label>
  )
}

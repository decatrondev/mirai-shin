import { useId } from 'react'

type Props = {
  label: string
  value: number
  min: number
  max: number
  step: number
  onChange: (value: number) => void
  /** El valor como se lee (por ejemplo «1,5×»), a la derecha de la etiqueta. */
  display?: string
  disabled?: boolean
}

/** Control deslizante con su etiqueta, como velocidad o brillo. */
export function RangeField({ label, value, min, max, step, onChange, display, disabled }: Props) {
  const id = useId()
  return (
    <label className="ms-field" htmlFor={id}>
      {display === undefined ? <span>{label}</span> : <span className="ms-field-top"><span>{label}</span><b>{display}</b></span>}
      <input id={id} type="range" min={min} max={max} step={step} value={value} disabled={disabled} aria-label={label} aria-valuetext={display} onChange={e => onChange(+e.target.value)} />
    </label>
  )
}

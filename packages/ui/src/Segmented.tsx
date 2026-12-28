import { useId } from 'react'

type Props<T extends string> = {
  label: string
  /** Sin valor, ninguna queda marcada. */
  value: T | undefined
  options: readonly { value: T; label: string }[]
  onChange: (value: T) => void
}

/** Elegir una entre pocas opciones, todas a la vista. Son radios: se maneja con las flechas. */
export function Segmented<T extends string>({ label, value, options, onChange }: Props<T>) {
  const name = useId()
  return (
    <fieldset className="ms-seg">
      <legend>{label}</legend>
      <div>
        {options.map(o => (
          <label key={o.value}>
            <input type="radio" name={name} checked={o.value === value} onChange={() => onChange(o.value)} />
            <span>{o.label}</span>
          </label>
        ))}
      </div>
    </fieldset>
  )
}

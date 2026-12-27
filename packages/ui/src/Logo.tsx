import { FLAME, FLAME_SMALL, KANJI, KANJI_TRANSFORM } from './logo-paths'

/** El logo con los colores del tema. `small` = la llama sola, para 32 px o menos. */
export function Logo({ size, small, title }: { size: number | string; small?: boolean; title?: string }) {
  return (
    <svg
      className="ms-logo" viewBox={small ? '150 205 562 562' : '0 0 1000 1000'} style={{ width: size, height: size }}
      role={title ? 'img' : undefined} aria-label={title} aria-hidden={title ? undefined : true}
    >
      {small ? (
        <path fill="var(--accent)" fillRule="evenodd" d={FLAME_SMALL} />
      ) : (
        <g transform="translate(98 76) scale(1.02)">
          <path fill="currentColor" transform={KANJI_TRANSFORM} d={KANJI} />
          <path fill="var(--accent)" fillRule="evenodd" d={FLAME} />
        </g>
      )}
    </svg>
  )
}

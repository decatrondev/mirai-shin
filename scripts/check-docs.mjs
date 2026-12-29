// Validador de la documentación: cada página existe en inglés (docs/) y en español (docs/es/) con los
// mismos títulos y tablas del mismo largo, y todo enlace interno lleva a un archivo y a un título que existen.
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const pages = dir => readdirSync(join(root, dir)).filter(f => f.endsWith('.md'))
const read = file => readFileSync(file, 'utf8').replace(/\r/g, '')
/** Sin los bloques de código: ahí «#» y «[…]» no son títulos ni enlaces. */
const text = file => read(file).replace(/^```[\s\S]*?^```/gm, '')
const titles = file => [...text(file).matchAll(/^(#+) (.+)$/gm)].map(m => ({ level: m[1].length, title: m[2] }))
/** El ancla que GitHub le pone a un título. */
const anchor = title => title.toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replace(/ /g, '-')

const problems = []
const en = pages('docs'), es = pages('docs/es')
for (const f of en) if (!es.includes(f)) problems.push(`docs/es/${f}: falta (está en docs/)`)
for (const f of es) if (!en.includes(f)) problems.push(`docs/${f}: falta (está en docs/es/)`)
for (const f of en.filter(f => es.includes(f))) {
  const [a, b] = [join(root, 'docs', f), join(root, 'docs/es', f)]
  const levels = file => titles(file).map(t => t.level).join('')
  if (levels(a) !== levels(b)) problems.push(`${f}: los títulos no son los mismos en los dos idiomas`)
  const rows = file => (text(file).match(/^\|/gm) ?? []).length
  if (rows(a) !== rows(b)) problems.push(`${f}: las tablas no tienen las mismas filas en los dos idiomas`)
}

const files = [...en.map(f => `docs/${f}`), ...es.map(f => `docs/es/${f}`), 'README.md', 'README.es.md', 'CONTRIBUTING.md', 'CONTRIBUTING.es.md']
for (const name of files) {
  const file = join(root, name)
  for (const [, href] of text(file).matchAll(/\]\(([^)\s]+)\)/g)) {
    if (/^[a-z]+:/.test(href)) continue
    const [path, hash] = href.split('#')
    const target = path ? resolve(dirname(file), path) : file
    if (!existsSync(target)) problems.push(`${name}: el enlace «${href}» no lleva a ningún archivo`)
    else if (hash && !titles(target).some(t => anchor(t.title) === hash)) problems.push(`${name}: «${href}»: ${relative(root, target)} no tiene ese título`)
  }
}

// Las direcciones que abren las guías de la app, comprobadas contra los archivos de aquí.
const { base, ...languages } = JSON.parse(read(join(root, 'apps/app/docs.json')))
for (const [lang, sections] of Object.entries(languages)) {
  for (const [section, href] of Object.entries(sections)) {
    const [path, hash] = href.split('#')
    const target = join(root, 'docs', path)
    if (!existsSync(target) || (hash && !titles(target).some(t => anchor(t.title) === decodeURIComponent(hash)))) problems.push(`apps/app/docs.json: ${lang}, ${section}: «${href}» no existe`)
  }
}
if (!base.endsWith('/docs/')) problems.push('apps/app/docs.json: «base» ya no es la carpeta docs/: hay que cambiar esta comprobación')

if (problems.length) {
  console.error(`Documentación: ${problems.length} problema(s).\n  ` + problems.join('\n  '))
  process.exit(1)
}
console.log(`Documentación: ${en.length} páginas en inglés y español, enlaces bien.`)

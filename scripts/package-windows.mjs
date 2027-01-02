// Arma el zip de prueba para Windows: la app, el servicio, el icono de la bandeja, miraishin-ctl, las DLL de video, ffmpeg y las licencias.
// Uso, en Windows: npm run package:windows
// Las DLL, ffmpeg.exe, licenses/ y VERSIONES.txt salen de packaging/windows/dist (lo que deja build-libmpv.sh) y tienen
// que ser los de packaging/windows/SHA256SUMS, igual que las licencias de packaging/windows/licenses (código que va
// dentro de esas DLL). Si falta o sobra algo, no arma nada.
import { execFileSync, spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const win = join(root, 'packaging/windows'), video = join(win, 'dist'), inner = join(win, 'licenses'), out = join(root, 'dist/windows')
const system = join(process.env.SystemRoot ?? 'C:\\Windows', 'System32')
const target = 'x86_64-pc-windows-msvc'
const stop = (what, list = []) => { console.error(`\nNo se armó el paquete. ${what}${list.map(l => '\n  ' + l).join('')}`); process.exit(1) }
if (process.platform !== 'win32' || process.arch !== 'x64') stop('Este comando corre en Windows de 64 bits.')

const read = file => readFileSync(file, 'utf8').replace(/\r/g, '')
const json = file => JSON.parse(read(join(root, file)))
const brand = json('brand.json')
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'inherit'] }).trim()
const sha = file => createHash('sha256').update(readFileSync(file)).digest('hex')
const files = dir => readdirSync(dir, { recursive: true }).map(f => join(dir, f)).filter(f => statSync(f).isFile())
const names = dir => files(dir).map(f => relative(dir, f).replaceAll('\\', '/')).sort()

/** Los archivos de una carpeta: «ruta dentro del paquete → archivo». */
const listing = (dir, prefix = '') => existsSync(dir) ? names(dir).map(f => [prefix + f, join(dir, f)]) : []
/** Compara esos archivos con una lista de «ruta → SHA-256». */
function compare(list, sums) {
  const there = new Set(list.map(([f]) => f))
  return [
    ...[...sums.keys()].filter(f => !there.has(f)).map(f => `falta ${f}`),
    ...list.flatMap(([f, file]) => !sums.has(f) ? [`sobra ${f}`] : sha(file) !== sums.get(f) ? [`no es el esperado: ${relative(root, file)}`] : []),
  ]
}

// 1. El video y sus licencias, antes de compilar nada.
const sums = new Map(read(join(win, 'SHA256SUMS')).trim().split('\n').map(l => [l.slice(66), l.slice(0, 64)]))
const wrong = compare([...listing(video), ...listing(inner, 'licenses/')], sums)
if (wrong.length) stop('packaging/windows/dist y packaging/windows/licenses no coinciden con packaging/windows/SHA256SUMS:', wrong)
console.log(`Video: ${sums.size} archivos con el SHA-256 esperado.`)

// 2. Los programas. El servicio, el icono y miraishin-ctl llevan adentro el runtime de Visual C++, que un Windows limpio no tiene
// (la app ya lo lleva: lo hace Tauri). Van en su propia carpeta de compilación para no rehacer la de siempre.
const version = JSON.parse(run('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked'])).packages.find(p => p.name === 'miraishin-daemon').version
const commit = run('git', ['rev-parse', 'HEAD']), dirty = run('git', ['status', '--porcelain']) !== ''
if (dirty) console.warn('Aviso: hay cambios sin commit. El zip lo dice en su nombre y no se debe repartir.')
const build = (cmd, args, env = {}, shell = false) => new Promise(done => spawn(cmd, args, { cwd: root, env: { ...process.env, ...env }, stdio: 'inherit', shell }).on('error', () => done(1)).on('close', done))
if (await build('npm', ['run', '-s', 'build:app'], {}, true)) stop('No compiló la interfaz.')
const codes = await Promise.all([
  build('cargo', ['build', '--release', '--locked', '--target', target, '-p', 'miraishin-daemon', '-p', 'miraishin-ctl', '-p', 'miraishin-tray'], { CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS: '-C target-feature=+crt-static' }),
  build('cargo', ['build', '--release', '--locked', '--features', 'tauri/custom-protocol', '--manifest-path', 'apps/app/src-tauri/Cargo.toml']),
])
if (codes.some(Boolean)) stop('No compiló algún programa: el motivo está arriba.')

// 3. La carpeta.
const name = `${brand.slug}-${version}-${commit.slice(0, 7)}${dirty ? '-con-cambios' : ''}-windows-x64`
const work = mkdtempSync(join(tmpdir(), 'paquete-')), stage = join(work, brand.name)
process.on('exit', () => rmSync(work, { recursive: true, force: true }))
cpSync(video, stage, { recursive: true })
cpSync(inner, join(stage, 'licenses'), { recursive: true })
const programs = ['miraishin-app.exe', 'miraishin-daemon.exe', 'miraishin-ctl.exe', 'miraishin-tray.exe']
cpSync(join(root, 'apps/app/src-tauri/target/release', programs[0]), join(stage, programs[0]))
// El fondo de ejemplo de la bienvenida, con su licencia.
cpSync(join(root, 'assets/example'), join(stage, 'example'), { recursive: true })
for (const p of programs.slice(1)) cpSync(join(root, 'target', target, 'release', p), join(stage, p))

const own = join(stage, 'licenses', brand.slug)
mkdirSync(own, { recursive: true })
for (const f of ['LICENSE', 'LICENSE-EXCEPTION.md']) cpSync(join(root, f), join(own, f))
for (const [file, lang] of [['LEEME.txt', 'es'], ['README.txt', 'en']]) {
  const texts = json(`packages/i18n/locales/${lang}/app.json`)
  const values = { brand: brand.name, appId: brand.appId, version, source: `${brand.repo}/tree/${commit}` }
  const text = read(join(win, file))
    .replace(/{{t ([\w.]+)}}/g, (all, key) => key.split('.').reduce((o, k) => o?.[k], texts) ?? all)
    .replace(/{{(\w+)}}/g, (all, key) => values[key] ?? all)
  if (text.includes('{{')) stop(`${file} nombra algo que no existe:`, text.match(/{{.*?}}/g))
  writeFileSync(join(stage, file), '\uFEFF' + text.replaceAll('\n', '\r\n'))
}

// 4. Las licencias de las bibliotecas que quedan dentro de los programas.
const isLicense = f => /^(licen[sc]e|copying|copyright|notice|unlicense|ofl)/i.test(f)
const licenseTexts = dir => readdirSync(dir, { withFileTypes: true }).flatMap(e =>
  !isLicense(e.name) ? [] : e.isDirectory() ? files(join(dir, e.name)).map(read) : [read(join(dir, e.name))]).map(t => t.trim()).filter(Boolean)
const mit = holders => `MIT License\n\nCopyright (c) ${holders}\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`

/** Un archivo con cada biblioteca, su licencia, de dónde sale y todos los textos, sin repetirlos. */
function notices(file, title, libs) {
  // Las que no traen su texto: el de otra del mismo proyecto o de la misma licencia (MPL), o el MIT con sus autores.
  for (const l of libs.filter(l => !l.texts.length)) {
    const same = libs.find(o => o !== l && o.texts.length && o.source === l.source) ?? (l.license === 'MPL-2.0' && libs.find(o => o.texts.length && o.license === 'MPL-2.0'))
    if (same) l.texts = same.texts
    else if (l.license === 'MIT') l.texts = [mit(l.authors || `the ${l.name} authors`)]
  }
  const without = libs.filter(l => !l.texts.length || !l.license).map(l => `${l.name} ${l.version} (${l.license})`)
  if (without.length) stop('Sin texto de licencia:', without)
  libs.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))
  const texts = new Map()
  for (const l of libs) for (const t of new Set(l.texts)) texts.set(t, [...(texts.get(t) ?? []), `${l.name} ${l.version}`])
  const line = '='.repeat(100)
  writeFileSync(join(stage, 'licenses', file), [title, '',
    ...libs.map(l => `${l.name} ${l.version} — ${l.license} — ${l.source}`), '',
    ...[...texts].flatMap(([t, who]) => [line, who.join(', '), line, '', t, '']),
  ].join('\n'))
  return libs.length
}

const crates = new Map()
for (const [manifest, roots] of [['Cargo.toml', ['miraishin-daemon', 'miraishin-ctl', 'miraishin-tray']], ['apps/app/src-tauri/Cargo.toml', ['miraishin-app']]]) {
  const data = JSON.parse(run('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', target, '--manifest-path', manifest]))
  const packages = new Map(data.packages.map(p => [p.id, p])), nodes = new Map(data.resolve.nodes.map(n => [n.id, n]))
  const seen = new Set(data.packages.filter(p => roots.includes(p.name)).map(p => p.id))
  // Solo lo que queda dentro del programa: no lo que se usa para compilar o para las pruebas.
  for (const id of seen) for (const d of nodes.get(id).deps) if (d.dep_kinds.some(k => k.kind === null)) seen.add(d.pkg)
  for (const id of seen) {
    const p = packages.get(id)
    if (p.source) crates.set(`${p.name} ${p.version}`, { name: p.name, version: p.version, license: p.license, authors: p.authors.join(', '), source: `https://crates.io/crates/${p.name}/${p.version}`, repository: p.repository, texts: licenseTexts(dirname(p.manifest_path)) })
  }
}
const rust = [...crates.values()]
// Para completar textos se mira el proyecto, no la página de cada biblioteca.
const byRepo = new Map(rust.filter(c => c.texts.length && c.repository).map(c => [c.repository, c.texts]))
for (const c of rust) if (!c.texts.length) c.texts = byRepo.get(c.repository) ?? []

const modules = new Map()
const addModule = pkg => {
  const dir = join(root, 'node_modules', pkg), p = JSON.parse(read(join(dir, 'package.json')))
  if (modules.has(pkg)) return
  if (!pkg.startsWith('@mirai-shin/')) modules.set(pkg, { name: pkg, version: p.version, license: p.license, authors: p.author?.name ?? p.author, source: `https://www.npmjs.com/package/${pkg}/v/${p.version}`, texts: licenseTexts(dir) })
  Object.keys(p.dependencies ?? {}).forEach(addModule)
}
Object.keys(json('apps/app/package.json').dependencies).forEach(addModule)
const fonts = join(root, 'packages/ui/fonts')
for (const f of readdirSync(fonts).filter(isLicense)) modules.set(f, { name: basename(f, '.txt').replace(/^OFL-/, ''), version: '(fuente / font)', license: 'OFL-1.1', source: 'https://github.com/google/fonts', texts: [read(join(fonts, f)).trim()] })

const counts = [
  notices('rust.txt', 'Bibliotecas de Rust dentro de los programas / Rust libraries inside the programs', rust),
  notices('interfaz-ui.txt', 'Bibliotecas y fuentes de la interfaz / Interface libraries and fonts', [...modules.values()]),
]
const std = join(run('rustc', ['--print', 'sysroot']), 'share/doc/rust/COPYRIGHT-library.html')
if (!existsSync(std)) stop('Falta la licencia de la biblioteca estándar de Rust. Instálala con: rustup component add rust-docs')
cpSync(std, join(stage, 'licenses/rust-std.html'))
console.log(`Licencias: ${counts[0]} bibliotecas de Rust y ${counts[1]} de la interfaz.`)

// 5. Que no falte nada: toda DLL que pide un archivo está en la carpeta o es de Windows.
/** Las DLL que un .exe o .dll pide al abrirse (tabla de importación del formato PE). */
function imports(file) {
  const b = readFileSync(file), pe = b.readUInt32LE(60), optional = pe + 24, sections = optional + b.readUInt16LE(pe + 20)
  const offset = rva => {
    for (let i = 0, s = sections; i < b.readUInt16LE(pe + 6); i++, s += 40) {
      const start = b.readUInt32LE(s + 12)
      if (rva >= start && rva < start + b.readUInt32LE(s + 16)) return rva - start + b.readUInt32LE(s + 20)
    }
    throw new Error(`${basename(file)}: tabla de importación ilegible`)
  }
  const found = []
  for (let d = offset(b.readUInt32LE(optional + 120)); b.readUInt32LE(d + 12); d += 20) {
    const at = offset(b.readUInt32LE(d + 12))
    found.push(b.toString('latin1', at, b.indexOf(0, at)).toLowerCase())
  }
  return found
}
const inside = new Set(readdirSync(stage).map(f => f.toLowerCase()))
const binaries = readdirSync(stage).filter(f => /\.(exe|dll)$/i.test(f))
const missing = binaries.flatMap(f => imports(join(stage, f))
  // Las de Visual C++ pueden estar en esta PC y no en la de otra persona: no cuentan como de Windows.
  .filter(d => !inside.has(d) && !/^(api|ext)-ms-/.test(d) && (/^(vcruntime|msvcp|concrt|vcomp)/.test(d) || !existsSync(join(system, d))))
  .map(d => `${f} pide ${d}`))
if (missing.length) stop('Faltan DLL:', missing)
for (const p of programs) {
  if (!readFileSync(join(stage, p)).includes(Buffer.from(brand.name, 'utf16le'))) stop(`${p} no lleva el nombre de brand.json.`)
}
if (!readFileSync(join(stage, 'miraishin-daemon.exe')).includes('PerMonitorV2')) stop('El servicio no lleva su manifiesto.')

// 6. El zip, y se vuelve a abrir para comprobar que quedó igual.
mkdirSync(out, { recursive: true })
const zip = join(out, `${name}.zip`), tar = join(system, 'tar.exe'), back = join(work, 'vuelta')
rmSync(zip, { force: true })
run(tar, ['-a', '-c', '-f', zip, '-C', work, brand.name])
mkdirSync(back)
run(tar, ['-x', '-f', zip, '-C', back])
const broken = compare(listing(join(back, brand.name)), new Map(names(stage).map(f => [f, sha(join(stage, f))])))
if (broken.length) { rmSync(zip, { force: true }); stop('El zip no quedó igual que la carpeta:', broken) }
console.log(`\nListo: ${relative(root, zip)}\n${names(stage).length} archivos, ${(statSync(zip).size / 1048576).toFixed(1)} MB\nSHA-256 ${sha(zip)}`)

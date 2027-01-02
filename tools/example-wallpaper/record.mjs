// Graba «Brasa», el fondo de ejemplo, con el mismo dibujo de la landing (apps/landing/src/wallpaper/shader.ts).
// El de la landing no se repite: aquí el tiempo da una vuelta completa, así el último cuadro sigue en el primero.
// Uso: node tools/example-wallpaper/record.mjs <ffmpeg> <carpeta> [crf]   y abrir http://localhost:5195 en un navegador con tarjeta gráfica.
// Deja <alto>.webm de 1280×720 y 1920×1080, y su primer cuadro. El elegido va en assets/example/.
import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const [, , ffmpeg, out, crf = '14'] = process.argv
const root = join(dirname(fileURLToPath(import.meta.url)), '../..')
const FPS = 30, SECONDS = 12, SIZES = [[1280, 720], [1920, 1080]]
const source = readFileSync(join(root, 'apps/landing/src/wallpaper/shader.ts'), 'utf8')
const palettes = readFileSync(join(root, 'apps/landing/src/wallpaper/palettes.ts'), 'utf8')
const part = name => source.match(new RegExp(`${name} = \`([^]*?)\``))[1]
const colors = palettes.match(/'ember'.*\[(.*)\]/)[1].match(/#\w{6}/g)

// Cada `t` corre en línea recta; en la vuelta recorre el mismo largo en un círculo, a la misma velocidad.
let fragment = part('FRAG'), turns = 0
fragment = fragment.replace(/([+-]) t\*(\.\d+)/g, (_, sign, speed) => `${sign} turn(${speed}, ${(turns++ * 1.7).toFixed(1)})`)
if (turns !== 4 || colors.length !== 4) throw new Error('El dibujo de la landing cambió: revisar este guion')
fragment = fragment.replace('void main(){', `vec2 turn(float speed, float from){ float a = 6.2831853*t/${SECONDS}.; return speed*${SECONDS}.*1.41421/6.2831853*vec2(cos(a+from), sin(a+from)); }\nvoid main(){`)

const page = `<!doctype html><meta charset=utf-8><title>Brasa</title><body style="background:#111;color:#eee;font:16px sans-serif"><p id=p>…</p><canvas id=c style="width:60vw"></canvas><script type=module>
const rgb = ${JSON.stringify(colors)}.map(h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255))
for (const [w, h] of ${JSON.stringify(SIZES)}) {
  c.width = w; c.height = h
  const old = document.createElement('canvas'), g = (c.g ??= c.getContext('webgl2', { preserveDrawingBuffer: true })), sh = (k, s) => { const x = g.createShader(k); g.shaderSource(x, s); g.compileShader(x); if (!g.getShaderParameter(x, g.COMPILE_STATUS)) throw p.textContent = g.getShaderInfoLog(x); return x }
  const q = g.createProgram(); g.attachShader(q, sh(g.VERTEX_SHADER, ${JSON.stringify(part('VERT'))})); g.attachShader(q, sh(g.FRAGMENT_SHADER, ${JSON.stringify(fragment)})); g.linkProgram(q); g.useProgram(q)
  const u = n => g.getUniformLocation(q, n); g.viewport(0, 0, w, h); g.uniform2f(u('r'), w, h); g.uniform1f(u('b'), 1); g.uniform1f(u('e'), 2); rgb.forEach((x, i) => g.uniform3fv(u('c' + i), x))
  for (let f = 0; f < ${FPS * SECONDS}; f++) {
    g.uniform1f(u('t'), f / ${FPS}); g.drawArrays(g.TRIANGLES, 0, 3)
    const px = new Uint8Array(w * h * 4); g.readPixels(0, 0, w, h, g.RGBA, g.UNSIGNED_BYTE, px)
    await fetch('/' + h, { method: 'POST', body: px }); p.textContent = h + ': ' + (f + 1)
  }
  await fetch('/' + h + '/end', { method: 'POST' })
}
p.textContent = 'listo'</script>`

mkdirSync(out, { recursive: true })
const encoders = new Map()
function encoder(h) {
  const w = SIZES.find(s => s[1] === h)[0]
  const args = ['-y', '-v', 'error', '-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', `${w}x${h}`, '-r', String(FPS), '-i', '-',
    // WebGL empieza por abajo.
    '-vf', 'vflip,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p', '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-color_range', 'tv',
    '-c:v', 'libvpx-vp9', '-crf', crf, '-b:v', '0', '-g', '120', '-deadline', 'good', '-cpu-used', '2', '-row-mt', '1', '-threads', '4', '-an', join(out, `${h}.webm`)]
  const p = spawn(ffmpeg, args, { stdio: ['pipe', 'inherit', 'inherit'] })
  encoders.set(h, p)
  return p
}
let left = SIZES.length
createServer(async (req, res) => {
  if (req.method === 'GET') return void res.writeHead(200, { 'content-type': 'text/html' }).end(page)
  const [, h, end] = req.url.split('/'), p = encoders.get(+h) ?? encoder(+h)
  if (end) {
    p.stdin.end(); res.end()
    p.on('close', code => { console.log(`${h}: código ${code}, ${statSync(join(out, `${h}.webm`)).size} bytes`); if (--left === 0) process.exit(0) })
    return
  }
  const chunks = []
  for await (const x of req) chunks.push(x)
  if (!p.stdin.write(Buffer.concat(chunks))) await new Promise(r => p.stdin.once('drain', r))
  res.end()
}).listen(5195, '127.0.0.1', () => console.log('http://localhost:5195'))

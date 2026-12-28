/** Paisajes dibujados para las miniaturas de ejemplo (solo desarrollo). */
const COLORS = [
  ['#1b1446', '#5a3a9e', '#d77aa0', '#f2b9a0'], ['#071a24', '#0f4a5c', '#2fb3b8', '#9fe3dc'], ['#2a1030', '#b4473a', '#f08a3c', '#ffd27a'],
  ['#0d1d16', '#24513a', '#6fa982', '#d5e6d0'], ['#04050d', '#141c46', '#4a63b8', '#cfd9ff'], ['#0b1622', '#25425e', '#7aa0bf', '#e6eef5'],
]

export function drawThumb(n: number, width: number, height: number): string {
  const c = document.createElement('canvas')
  c.width = 320; c.height = Math.round(320 * height / width)
  const g = c.getContext('2d')!
  const [a, b, d, e] = COLORS[n % COLORS.length]
  const sky = g.createLinearGradient(0, 0, 0, c.height)
  sky.addColorStop(0, a); sky.addColorStop(.6, b); sky.addColorStop(1, d)
  g.fillStyle = sky; g.fillRect(0, 0, c.width, c.height)
  g.fillStyle = e; g.beginPath(); g.arc(60 + n * 47 % 200, c.height * .4, 18 + n % 3 * 6, 0, 7); g.fill()
  ;[b, a].forEach((color, layer) => {
    g.fillStyle = color; g.beginPath(); g.moveTo(0, c.height)
    for (let x = 0; x <= 320; x += 8) g.lineTo(x, c.height * (.66 + layer * .14) + Math.sin(x / (22 + n * 5) + layer * 2 + n) * 11)
    g.lineTo(320, c.height); g.fill()
  })
  return c.toDataURL('image/jpeg', .85).split(',')[1]
}

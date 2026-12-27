import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const brandPath = fileURLToPath(new URL('../../brand.json', import.meta.url))
const brand = JSON.parse(readFileSync(brandPath, 'utf8'))

// index.html usa %BRAND_NAME%: el nombre tampoco se escribe a mano ahí.
const brandHtml = (): Plugin => ({
  name: 'brand-html',
  transformIndexHtml: html => html.replaceAll('%BRAND_NAME%', brand.name),
})

export default defineConfig({
  plugins: [react(), brandHtml()],
  resolve: { alias: { '@brand': brandPath } },
  // WebView2 y WebKitGTK 4.1 recientes. Las fuentes van como archivo (la CSP no admite data: en fuentes).
  build: { target: ['es2022', 'safari16'], assetsInlineLimit: 0 },
  // Solo en este equipo: es para ver la interfaz con datos de ejemplo (src/demo.ts).
  server: { port: 5194, host: '127.0.0.1', strictPort: true },
})

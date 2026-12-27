import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import '@mirai-shin/ui/fonts.css'
import '@mirai-shin/ui/tokens.css'
import '@mirai-shin/ui/app.css'
import './styles.css'
import './i18n'
import { applyTheme, savedTheme } from './prefs'
import { openBackend } from './backend'
import { App } from './App'

applyTheme(savedTheme())
const backend = await openBackend()
createRoot(document.getElementById('root')!).render(<StrictMode><App backend={backend} /></StrictMode>)

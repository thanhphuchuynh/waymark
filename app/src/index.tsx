/* @refresh reload */
import '@fontsource/inter/400.css'
import '@fontsource/inter/500.css'
import '@fontsource/inter/600.css'
import '@fontsource/jetbrains-mono/400.css'
import '@fontsource/jetbrains-mono/500.css'
import 'katex/dist/katex.min.css'
import './theme.css'
import { render } from 'solid-js/web'
import App from './App'
import { loadSettings } from './lib/settings'

// Settings first, so the window doesn't jump from the defaults to what was saved.
loadSettings().then(() => render(() => <App />, document.getElementById('root') as HTMLElement))

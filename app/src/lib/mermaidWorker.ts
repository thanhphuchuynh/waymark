// Draws one diagram or formula at a time, off the main thread, so a slow one can be stopped.
import { renderMath } from './renderMath'
import { renderMermaid } from './renderMermaid'

// Tauri sends the content security policy with HTML only, so a worker has none of its own.
// Nothing drawn here needs the network: take it away.
for (const name of ['fetch', 'XMLHttpRequest', 'WebSocket', 'EventSource', 'WebTransport']) {
  Object.defineProperty(self, name, { value: undefined })
}

self.onmessage = async ({ data: { kind, source } }) => {
  self.postMessage(kind === 'mermaid' ? await renderMermaid(source, true) : renderMath(source, kind === 'block'))
}

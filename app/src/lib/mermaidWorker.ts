// Draws one diagram or formula at a time, off the main thread, so a slow one can be stopped.
import { renderMath } from './renderMath'
import { renderMermaid } from './renderMermaid'

self.onmessage = async ({ data: { kind, source } }) => {
  self.postMessage(kind === 'mermaid' ? await renderMermaid(source, true) : renderMath(source, kind === 'block'))
}

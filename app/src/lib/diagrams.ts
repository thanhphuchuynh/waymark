// Diagrams and formulas, drawn in a worker: a short source in a note can take minutes or all
// memory, and a worker can be thrown away. One at a time, so the time limit covers one picture.
import workerUrl from './mermaidWorker.ts?worker&url'

export type Kind = 'mermaid' | 'inline' | 'block'
export type Drawing = { svg: string; width: number; height: number } | { html: string } | { error: string }

export const LIMIT_MS = 5000
const TOO_SLOW = 'This took too long to draw.'
const FAILED = 'This could not be drawn.'

// In memory only, and cleared when a note locks.
const diagrams = { max: 200, map: new Map<string, Drawing>() }
const formulas = { max: 500, map: new Map<string, Drawing>() }
const cacheOf = (kind: Kind) => (kind === 'mermaid' ? diagrams : formulas)
export const drawingKey = (kind: Kind, source: string) => `${kind}\n${source}`

type Job = { kind: Kind; source: string; done: (drawing?: Drawing) => void }
// ponytail: first come, first drawn, also for a note that was left meanwhile. Cancel by owner if that wait shows.
let queue: Job[] = []
const pending = new Map<string, Promise<Drawing | undefined>>()
let worker: Worker | undefined
let timer: ReturnType<typeof setTimeout> | undefined

export const cachedDrawing = (kind: Kind, source: string) => cacheOf(kind).map.get(drawingKey(kind, source))

/** Resolves with nothing when the drawings were cleared before this one was made. */
export function draw(kind: Kind, source: string): Promise<Drawing | undefined> {
  const hit = cachedDrawing(kind, source)
  if (hit) return Promise.resolve(hit)
  const key = drawingKey(kind, source)
  let promise = pending.get(key)
  if (!promise) {
    promise = new Promise((done) => queue.push({ kind, source, done }))
    pending.set(key, promise)
    next()
  }
  return promise
}

function next() {
  const job = queue[0]
  if (!job || timer !== undefined) return
  // Neither a slow moment nor a worker that failed is cached: opening the note again tries again.
  const fail = (error: string) => { stop(); finish({ error }, false) }
  timer = setTimeout(() => fail(TOO_SLOW), LIMIT_MS)
  try {
    const current = (worker ??= start())
    // A late word from a stopped worker is not about this job.
    current.onmessage = (e) => { if (current === worker) finish(e.data) }
    // Out of memory, or it didn't load.
    current.onerror = () => { if (current === worker) fail(FAILED) }
    current.postMessage({ kind: job.kind, source: job.source })
  } catch {
    // Later, not from inside draw(): its caller is in the middle of showing the note.
    queueMicrotask(() => { if (queue[0] === job) fail(FAILED) })
  }
}

// A worker takes its content security policy from its own response, and Tauri sends one with HTML
// only. A worker started from a blob takes the page's, so the blob only imports the real file.
let script: string | undefined
function start() {
  const file = JSON.stringify(new URL(workerUrl, import.meta.url).href)
  script ??= URL.createObjectURL(new Blob([`import ${file}`], { type: 'text/javascript' }))
  return new Worker(script, { type: 'module' })
}

function finish(drawing: Drawing, keep = true) {
  clearTimeout(timer)
  timer = undefined
  const job = queue.shift()
  if (!job) return
  const { max, map } = cacheOf(job.kind)
  const key = drawingKey(job.kind, job.source)
  if (keep) map.set(key, drawing)
  if (map.size > max) map.delete(map.keys().next().value!)
  pending.delete(key)
  job.done(drawing)
  next()
}

function stop() {
  worker?.terminate()
  worker = undefined
}

/** Forgets every picture and whatever is still being drawn. */
export function clearDrawings() {
  clearTimeout(timer)
  timer = undefined
  stop()
  const dropped = queue
  queue = []
  pending.clear()
  diagrams.map.clear()
  formulas.map.clear()
  dropped.forEach((job) => job.done())
}

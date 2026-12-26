// jsdom has no Worker: this one records what it is asked, and answers when the test says so.
// Vitest can't make a blob address out of a jsdom Blob, and nothing here would load one.
URL.createObjectURL = () => 'blob:fake'

export class FakeWorker {
  static all: FakeWorker[] = []
  asked: { kind: string; source: string }[] = []
  terminated = false
  onmessage?: (e: { data: unknown }) => void
  onerror?: () => void
  constructor() { FakeWorker.all.push(this) }
  postMessage(job: { kind: string; source: string }) { this.asked.push(job) }
  terminate() { this.terminated = true }
  answer(data: unknown = { svg: `<svg xmlns="http://www.w3.org/2000/svg">${this.asked[this.asked.length - 1].source}</svg>`, width: 10, height: 20 }) {
    this.onmessage!({ data })
  }
}

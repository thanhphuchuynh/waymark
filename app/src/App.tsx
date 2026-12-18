import { createResource } from 'solid-js'
import { api } from './api'

export default function App() {
  const [notes] = createResource(() => api.listNotes({ trashed: false }))
  return <main>Waymark — {notes()?.length ?? 0} notes</main>
}

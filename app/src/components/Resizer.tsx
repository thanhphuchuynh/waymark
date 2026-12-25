// The handle on a border: drag it, or focus it and use the arrows. All its numbers are pixels.
import { createSignal } from 'solid-js'

export default function Resizer(props: {
  label: string
  value: number
  min: number
  max: number
  text: string
  grows: 'right' | 'left' // the way the value grows
  onChange: (px: number) => void
  onCommit: () => void
  onReset: () => void
}) {
  const [drag, setDrag] = createSignal<{ x: number; value: number }>()
  let changed = false

  const sign = () => (props.grows === 'right' ? 1 : -1)
  const change = (px: number) => {
    changed = true
    props.onChange(Math.round(Math.min(Math.max(px, props.min), props.max)))
  }
  // A drag or a held key is saved once, when it ends.
  const commit = () => {
    setDrag()
    if (!changed) return
    changed = false
    props.onCommit()
  }

  return (
    <div
      class="resizer"
      role="separator"
      aria-orientation="vertical"
      aria-label={props.label}
      aria-valuenow={props.value}
      aria-valuemin={props.min}
      aria-valuemax={props.max}
      aria-valuetext={props.text}
      tabindex="0"
      data-dragging={drag() ? '' : undefined}
      onMouseDown={(e) => e.preventDefault()} // the caret stays in the editor
      onPointerDown={(e) => {
        if (e.button !== 0) return
        e.currentTarget.setPointerCapture(e.pointerId) // moves outside the window still arrive
        setDrag({ x: e.clientX, value: props.value })
      }}
      onPointerMove={(e) => {
        const from = drag()
        if (!from) return
        if (!(e.buttons & 1)) return commit() // released where we couldn't hear it
        change(from.value + (e.clientX - from.x) * sign())
      }}
      onPointerUp={commit}
      onPointerCancel={commit}
      onLostPointerCapture={commit}
      onKeyDown={(e) => {
        if (e.ctrlKey || e.metaKey || e.altKey) return
        const way = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
        if (!way && e.key !== 'Enter') return
        e.preventDefault()
        if (way) change(props.value + 16 * way * sign())
        else props.onReset()
      }}
      onKeyUp={commit}
      onBlur={commit}
      onDblClick={() => props.onReset()}
    />
  )
}

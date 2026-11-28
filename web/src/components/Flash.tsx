import { useEffect, useRef, type ReactNode } from 'react'

/** Table cell that briefly flashes yellow when `value` changes (not on first render). */
export function FlashCell({
  value,
  className,
  children,
}: {
  value: string | number | null
  className?: string
  children?: ReactNode
}) {
  const ref = useRef<HTMLTableCellElement>(null)
  const prev = useRef(value)
  useEffect(() => {
    const el = ref.current
    if (!el || prev.current === value) return
    const was = prev.current
    prev.current = value
    if (was == null || value == null) return
    el.classList.remove('flash')
    void el.offsetWidth // restart animation
    el.classList.add('flash')
  }, [value])
  return (
    <td ref={ref} className={className}>
      {children}
    </td>
  )
}

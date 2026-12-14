// Arrow-key navigation for the page list: Tab enters the list once (roving tabindex: one item is tabbable, the rest
// -1), Up / Down move, Home / End jump, a letter jumps to the next item starting with it. The list is flat; pages not
// built yet are in it, disabled, so the keyboard reaches them and hears why.
import { useEffect, type KeyboardEvent, type RefObject } from 'react'

const ITEM = '[data-sidebar="menu-button"], [data-nav-item]'
const visible = (el: HTMLElement) => el.checkVisibility?.() ?? el.offsetParent !== null

function items(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(ITEM)].filter(visible)
}

/** Exactly one item takes Tab: the focused one, else the current page (or its group), else the first. */
function settle(root: HTMLElement, keep?: HTMLElement) {
  const list = items(root)
  if (!list.length) return
  const current =
    (keep && list.includes(keep) ? keep : undefined) ??
    list.find((el) => el.hasAttribute('data-roving-current')) ??
    list.find((el) => ['true', ''].includes(el.getAttribute('data-active') ?? 'no')) ??
    list[0]!
  for (const el of root.querySelectorAll<HTMLElement>('[data-roving-current]')) el.removeAttribute('data-roving-current')
  current.setAttribute('data-roving-current', '')
  for (const el of list) el.tabIndex = el === current ? 0 : -1
}

export function useRovingList(ref: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const root = ref.current
    if (!root) return
    settle(root)
    // the list changes with the role: keep one tabbable item
    const mo = new MutationObserver(() => settle(root, document.activeElement as HTMLElement))
    mo.observe(root, { childList: true, subtree: true })
    const onFocus = (e: FocusEvent) => settle(root, e.target as HTMLElement)
    root.addEventListener('focusin', onFocus)
    return () => {
      mo.disconnect()
      root.removeEventListener('focusin', onFocus)
    }
  }, [ref])

  return (e: KeyboardEvent<HTMLElement>) => {
    const root = ref.current
    const el = document.activeElement as HTMLElement | null
    if (!root || !el || !root.contains(el) || !el.matches(ITEM)) return
    const list = items(root)
    const at = list.indexOf(el)
    const focus = (t: HTMLElement | undefined) => {
      if (!t) return
      e.preventDefault()
      e.stopPropagation()
      t.focus()
    }
    switch (e.key) {
      case 'ArrowDown':
        return focus(list[Math.min(list.length - 1, at + 1)])
      case 'ArrowUp':
        return focus(list[Math.max(0, at - 1)])
      case 'Home':
        return focus(list[0])
      case 'End':
        return focus(list[list.length - 1])
      default:
        if (e.key.length === 1 && /\S/.test(e.key) && !e.ctrlKey && !e.altKey && !e.metaKey) {
          const k = e.key.toLowerCase()
          const label = (x: HTMLElement) => (x.getAttribute('aria-label') || x.textContent || '').trim().toLowerCase()
          const next = [...list.slice(at + 1), ...list.slice(0, at)].find((x) => label(x).startsWith(k))
          return focus(next)
        }
    }
  }
}

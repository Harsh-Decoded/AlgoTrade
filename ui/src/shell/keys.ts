// Keyboard chords (DESIGN.md §9). Pure: an event becomes a chord string like "Ctrl Shift N", written the way the menus,
// tooltips and the shortcuts sheet show it, so one string is both the binding and its label.

export type KeyLike = Pick<KeyboardEvent, 'key' | 'code' | 'ctrlKey' | 'shiftKey' | 'altKey' | 'metaKey'>

const CODE_NAMES: Record<string, string> = {
  Minus: '−',
  NumpadSubtract: '−',
  Equal: '=',
  NumpadAdd: '+',
  NumpadMultiply: '*',
  Backslash: '\\',
  Comma: ',',
  Slash: '/',
  Period: '.',
  Semicolon: ';',
  Quote: "'",
  BracketLeft: '[',
  BracketRight: ']',
  Backquote: '`',
  Space: 'Space',
  Enter: 'Enter',
  NumpadEnter: 'Enter',
  Tab: 'Tab',
  Escape: 'Esc',
  Delete: 'Delete',
  Backspace: 'Backspace',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ContextMenu: 'Menu',
}

/** The key part of a chord: letters and digits by physical key (so Shift and keyboard layout do not change them). */
export function keyName(e: Pick<KeyboardEvent, 'key' | 'code'>): string | null {
  const c = e.code
  if (/^Key[A-Z]$/.test(c)) return c.slice(3)
  if (/^Digit[0-9]$/.test(c)) return c.slice(5)
  if (/^Numpad[0-9]$/.test(c)) return c.slice(6)
  if (/^F([1-9]|1[0-2])$/.test(c)) return c
  if (CODE_NAMES[c]) return CODE_NAMES[c]
  if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return null
  return e.key.length === 1 ? e.key.toUpperCase() : e.key
}

/** "Ctrl Alt Shift K" (modifiers in that order); null for a lone modifier. Meta counts as Ctrl. */
export function chord(e: KeyLike): string | null {
  const k = keyName(e)
  if (!k) return null
  const parts: string[] = []
  if (e.ctrlKey || e.metaKey) parts.push('Ctrl')
  if (e.altKey) parts.push('Alt')
  if (e.shiftKey) parts.push('Shift')
  parts.push(k)
  return parts.join(' ')
}

/** Whether a pressed chord matches one of the bindings ("Ctrl K" or ["F1", "Ctrl /"]). */
export function matches(pressed: string | null, keys: string | readonly string[] | undefined): boolean {
  if (!pressed || !keys) return false
  return (typeof keys === 'string' ? [keys] : keys).includes(pressed)
}

/** Typing into a field: plain keys and Shift chords belong to the field, not to the app. */
export function isTyping(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null
  if (!el || !el.tagName) return false
  return el.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName)
}

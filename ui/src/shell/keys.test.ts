import { describe, expect, it } from 'vitest'
import { chord, isTyping, keyName, matches } from './keys'
import { searchScore } from './search'

const ev = (code: string, key: string, m: Partial<Record<'ctrlKey' | 'shiftKey' | 'altKey' | 'metaKey', boolean>> = {}) => ({
  code,
  key,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  ...m,
})

describe('chord', () => {
  it('names letters by physical key, whatever Shift does to the character', () => {
    expect(chord(ev('KeyN', 'N', { ctrlKey: true, shiftKey: true }))).toBe('Ctrl Shift N')
    expect(chord(ev('KeyK', 'k', { metaKey: true }))).toBe('Ctrl K')
  })
  it('orders modifiers Ctrl Alt Shift', () => {
    expect(chord(ev('KeyF', 'f', { altKey: true, ctrlKey: true }))).toBe('Ctrl Alt F')
    expect(chord(ev('Digit1', '!', { altKey: true, shiftKey: true }))).toBe('Alt Shift 1')
  })
  it('writes punctuation the way the shortcut sheet shows it', () => {
    expect(chord(ev('Minus', '-', { ctrlKey: true }))).toBe('Ctrl −')
    expect(chord(ev('Equal', '+', { ctrlKey: true, shiftKey: true }))).toBe('Ctrl Shift =')
    expect(chord(ev('Backslash', '\\', { ctrlKey: true }))).toBe('Ctrl \\')
    expect(chord(ev('ArrowLeft', 'ArrowLeft', { altKey: true }))).toBe('Alt Left')
    expect(chord(ev('Escape', 'Escape'))).toBe('Esc')
    expect(chord(ev('F10', 'F10', { shiftKey: true }))).toBe('Shift F10')
  })
  it('ignores a lone modifier', () => {
    expect(chord(ev('AltLeft', 'Alt', { altKey: true }))).toBeNull()
    expect(keyName({ code: 'ShiftLeft', key: 'Shift' })).toBeNull()
  })
})

describe('matches', () => {
  it('takes one binding or a list', () => {
    expect(matches('F1', ['F1', 'Ctrl /'])).toBe(true)
    expect(matches('Ctrl /', ['F1', 'Ctrl /'])).toBe(true)
    expect(matches('Ctrl K', 'Ctrl K')).toBe(true)
    expect(matches('Ctrl J', 'Ctrl K')).toBe(false)
    expect(matches(null, 'Ctrl K')).toBe(false)
  })
})

describe('isTyping', () => {
  it('is true for fields only', () => {
    expect(isTyping({ tagName: 'INPUT', isContentEditable: false } as unknown as EventTarget)).toBe(true)
    expect(isTyping({ tagName: 'DIV', isContentEditable: true } as unknown as EventTarget)).toBe(true)
    expect(isTyping({ tagName: 'BUTTON', isContentEditable: false } as unknown as EventTarget)).toBe(false)
    expect(isTyping(null)).toBe(false)
  })
})

describe('searchScore', () => {
  it('matches words, ranks a name that starts with the first word first', () => {
    expect(searchScore('About PrimeRMS Help', 'about')).toBe(1)
    expect(searchScore('NEAT basket neat trade dump square off close out', 'about')).toBe(0)
    expect(searchScore('Margin report Risk', 'margin rep')).toBe(1)
    expect(searchScore('Peak margin Risk', 'margin')).toBe(0.7)
    expect(searchScore('Anything', '')).toBe(1)
  })
})

// Text onto the clipboard from a key press: the async clipboard API where the page is secure (HTTPS, localhost), else
// a hidden text box copied the old way (the plain-HTTP LAN preview has no async API).
export function copyText(text: string): boolean {
  if (navigator.clipboard && window.isSecureContext) {
    void navigator.clipboard.writeText(text)
    return true
  }
  const back = document.activeElement instanceof HTMLElement ? document.activeElement : null
  const box = document.createElement('textarea')
  box.value = text
  box.readOnly = true
  box.style.position = 'fixed'
  box.style.opacity = '0'
  document.body.append(box)
  box.select()
  let ok = false
  try {
    ok = document.execCommand('copy')
  } catch {
    ok = false
  }
  box.remove()
  back?.focus()
  return ok
}

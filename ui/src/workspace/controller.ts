// The page area. The URL path names the page: opening a page navigates there, so Back / Forward work, and the shell
// renders the page of the current path. Everything that opens a page (sidebar, search, toasts, shortcuts) calls
// `workspace.open`; the shell binds the router's navigate and reports the shown path.

class PageArea {
  private navigate: ((path: string) => void) | undefined
  private canOpen: (path: string) => boolean = () => false
  /** the path of the page on screen ('' before the shell has shown one) */
  active = ''

  /** The shell connects the router (navigate) and the built-page check; unbinding leaves `open` a no-op. */
  bind(navigate: ((path: string) => void) | undefined, canOpen: (path: string) => boolean = () => false) {
    this.navigate = navigate
    this.canOpen = canOpen
  }

  /** Open a page in place of the current one (pages not built yet are ignored). */
  open(path: string) {
    if (path === this.active || !this.navigate || !this.canOpen(path)) return
    this.navigate(path)
  }

  /** The shell reports the page it now shows. */
  shown(path: string) {
    this.active = path
  }
}

export const workspace = new PageArea()

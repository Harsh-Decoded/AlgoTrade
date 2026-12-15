// The page area. The URL path names the page: opening a page navigates there, so Back / Forward work, and the shell
// renders the page of the current path. Everything that opens a page (sidebar, search, toasts, shortcuts) calls
// `workspace.open`; an in-app link with a query (an alert's "Add alert" button) calls `workspace.openLink`, and its
// page reads the query from the URL. The shell binds the router's navigate and reports the shown path.

/** A link's query, as the URL's search. */
export type LinkSearch = Record<string, string>

/** An in-app link, "/strategies?strategy=…&add_alert=NIFTY", as its page's path and its query. */
export function splitLink(href: string): { path: string; search: LinkSearch } {
  const at = href.indexOf('?')
  if (at < 0) return { path: href, search: {} }
  return { path: href.slice(0, at), search: Object.fromEntries(new URLSearchParams(href.slice(at + 1))) }
}

class PageArea {
  private navigate: ((path: string, search?: LinkSearch) => void) | undefined
  private canOpen: (path: string) => boolean = () => false
  /** the path of the page on screen ('' before the shell has shown one) */
  active = ''

  /** The shell connects the router (navigate) and the built-page check; unbinding leaves `open` a no-op. */
  bind(navigate: ((path: string, search?: LinkSearch) => void) | undefined, canOpen: (path: string) => boolean = () => false) {
    this.navigate = navigate
    this.canOpen = canOpen
  }

  /** Open a page in place of the current one (pages not built yet are ignored). */
  open(path: string) {
    if (path === this.active || !this.navigate || !this.canOpen(path)) return
    this.navigate(path)
  }

  /** Follow an in-app link; one with a query navigates even to the page on screen, which then reads the query. */
  openLink(href: string) {
    const { path, search } = splitLink(href)
    if (Object.keys(search).length === 0) return this.open(path)
    if (!this.navigate || !this.canOpen(path)) return
    this.navigate(path, search)
  }

  /** The shell reports the page it now shows. */
  shown(path: string) {
    this.active = path
  }
}

export const workspace = new PageArea()

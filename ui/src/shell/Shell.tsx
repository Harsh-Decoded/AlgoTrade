// The shell (PrimeRMS ui-new layout): the page list runs the full height on the left (a rail of page groups, the full
// list or hidden); beside it the top bar, the page on its own rounded panel and the status bar, all on one grey ground
// with no lines. The URL path names the page; a path with no built page falls back to the Dashboard.
import { useEffect, type CSSProperties } from 'react'
import { useLocation, useNavigate } from '@tanstack/react-router'
import { SidebarProvider } from '@/components/ui/sidebar'
import { RunsDialogs } from '@/components/app/runsDialogs'
import { PagePanel } from '@/components/app/surfaces'
import { useLatest } from '@/hooks/use-latest'
import { useHealth } from '@/lib/engine/health'
import { isBool, usePref, useSidebarMode } from '@/lib/prefs'
import { toast } from '@/lib/toast'
import { cn } from '@/lib/utils'
import { splitLink, workspace } from '@/workspace/controller'
import { PAGES, routeOf } from '@/workspace/pages'
import { AccountDialogs } from '@/pages/accounts/AccountDialogs'
import { Workspace } from '@/workspace/Workspace'
import { AboutDialog } from './About'
import { AppearanceSheet } from './AppearanceSheet'
import { useCommands, type Command } from './commands'
import { chord, isTyping, matches } from './keys'
import { DatabaseBanner, SearchDialog, ShortcutsSheet } from './Overlays'
import { PageSidebar } from './PageSidebar'
import { StatusBar } from './StatusBar'
import { TopBar } from './TopBar'

/** One keydown listener for every command with keys (fields keep plain keys and Shift chords). */
function useGlobalKeys(commands: Command[]) {
  const ref = useLatest(commands)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const c = chord(e)
      if (!c) return
      const plain = !e.ctrlKey && !e.metaKey && !e.altKey && !/^(Shift )?F\d+$/.test(c)
      if (plain && isTyping(e.target)) return
      const cmd = ref.current.find((x) => !x.keysShownOnly && matches(c, x.keys))
      if (!cmd || cmd.disabled) return
      e.preventDefault()
      e.stopPropagation()
      cmd.run()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [ref])
}

function ShellBody() {
  const navigate = useNavigate()
  const location = useLocation()
  const commands = useCommands()
  const health = useHealth()
  const [statusBar] = usePref<boolean>('shell.statusbar', true, isBool)
  const { shown } = useSidebarMode()
  useGlobalKeys(commands)

  // every page open goes through the router; toasts with a link open their page the same way
  useEffect(() => {
    workspace.bind(
      (to, search) => navigate({ to, search: search ?? {} }),
      (path) => !!routeOf(path),
    )
    toast.setNavigate((to) => (routeOf(splitLink(to).path) ? workspace.openLink(to) : navigate({ to })))
    return () => {
      workspace.bind(undefined)
      toast.setNavigate(null)
    }
  }, [navigate])

  // the page of the URL; a path with no built page falls back to the Dashboard, replaced, not pushed
  const page = routeOf(location.pathname)
  useEffect(() => {
    if (!page) navigate({ to: '/', replace: true })
  }, [page, navigate])
  useEffect(() => {
    if (page) workspace.shown(page.path)
  }, [page])

  const side = shown ? 'mr-2' : 'mx-2'
  const database = health?.database
  return (
    <>
      <PageSidebar pages={PAGES} active={page?.path ?? ''} />
      {/* the shell ground: top bar and status bar stand on it, the page on its own panel */}
      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col bg-sidebar">
        <TopBar />
        {database?.state === 'down' && <DatabaseBanner since={database.since} recheckSecs={health!.recheck_secs} className={cn('mb-2', side)} />}
        <PagePanel className={cn('min-h-0 min-w-0', side, !statusBar && 'mb-2')}>
          <div className="min-h-0 flex-1">{page && <Workspace page={page} />}</div>
        </PagePanel>
        {statusBar && <StatusBar />}
      </div>
      <SearchDialog pages={PAGES} commands={commands} />
      <ShortcutsSheet commands={commands} />
      <AppearanceSheet />
      <AccountDialogs />
      <RunsDialogs onOpenRunning={() => workspace.open('/running')} />
      {!statusBar && <AboutDialog />}
    </>
  )
}

export function Shell() {
  const [statusBar] = usePref<boolean>('shell.statusbar', true, isBool)
  // the stock sidebar is open (full list) or collapsed, and its collapsible kind picks what collapsed is: the rail of
  // group icons while shown, nothing while hidden. Every toggle the stock parts make (Ctrl B, the top-left button) shows
  // or hides it; the rail / full list switch is the button at its foot.
  const { shown, full, toggleShown } = useSidebarMode()
  return (
    <SidebarProvider
      open={shown && full}
      onOpenChange={toggleShown}
      className="h-svh min-h-0 overflow-hidden"
      // the rail is wide enough for each group's name under its icon, and grows with the text size picked (66 px at 12)
      style={{ '--header-height': '2.5rem', '--status-height': statusBar ? '1.75rem' : '0px', '--sidebar-width-icon': 'calc(var(--text-xs) * 5.5)' } as CSSProperties}
    >
      <ShellBody />
    </SidebarProvider>
  )
}

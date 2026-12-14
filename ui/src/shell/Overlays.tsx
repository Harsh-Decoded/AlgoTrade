// Shell overlays, each a stock shadcn piece (PrimeRMS ui-new): search (CommandDialog + Command), keyboard shortcuts
// (Sheet + filter + Kbd), and the database-lost banner (Alert, decision 0023 pick 7).
import { useEffect, useMemo, useState } from 'react'
import { CircleXIcon, RotateCwIcon, SearchIcon } from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandShortcut } from '@/components/ui/command'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Separator } from '@/components/ui/separator'
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '@/components/ui/sheet'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { EmptyState } from '@/components/app/states'
import { DangerAlert } from '@/components/app/surfaces'
import { Keys } from '@/components/app/text'
import { engine } from '@/lib/engine/api'
import { fmtClock, toMs } from '@/lib/format'
import { shell, useShell } from '@/lib/shellState'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'
import { isBuilt, NUMBERED, type PageDef } from '@/workspace/pages'
import type { Command as AppCommand, KeyGroup } from './commands'
import { searchScore } from './search'

/**
 * Ctrl K, the search launcher: the built pages with their shortcut, then the actions with their keys (a disabled one
 * says why). Enter opens the page in place of the current one.
 */
export function SearchDialog({ pages, commands }: { pages: PageDef[]; commands: AppCommand[] }) {
  const { overlay } = useShell()
  const open = overlay === 'palette'
  const [q, setQ] = useState('')
  // each opening starts with an empty search (adjusted while rendering, not in an effect)
  const [wasOpen, setWasOpen] = useState(open)
  if (open !== wasOpen) {
    setWasOpen(open)
    if (open) setQ('')
  }
  const go = (path: string) => {
    shell.close()
    workspace.open(path)
  }
  const run = (fn: () => void) => {
    shell.close()
    fn()
  }
  const built = pages.filter(isBuilt)
  const actions = commands.filter((c) => c.inSearch !== false)
  const shortcut = (path: string) => (NUMBERED.includes(path) ? `Ctrl ${NUMBERED.indexOf(path) + 1}` : undefined)

  return (
    <CommandDialog
      open={open}
      onOpenChange={(o) => (o ? shell.open('palette') : shell.close())}
      title="Search"
      description="Pages and actions"
      className="top-1/8 sm:max-w-xl"
    >
      <Command filter={searchScore}>
        <CommandInput placeholder="Search pages and actions" value={q} onValueChange={setQ} />
        <CommandList>
          <CommandEmpty>Nothing matches.</CommandEmpty>
          <CommandGroup heading="Pages">
            {built.map((p) => (
              <CommandItem key={p.path} value={`${p.label} ${p.keywords ?? ''} ${p.path}`} onSelect={() => go(p.path)}>
                <p.icon />
                {p.label}
                {shortcut(p.path) && <CommandShortcut>{shortcut(p.path)}</CommandShortcut>}
              </CommandItem>
            ))}
          </CommandGroup>
          <CommandGroup heading="Actions">
            {actions.map((c) => (
              <CommandItem key={c.id} value={`${c.label} ${c.keywords ?? ''}`} disabled={!!c.disabled} onSelect={() => run(c.run)}>
                {c.icon && <c.icon />}
                <span className="flex flex-col">
                  {c.label}
                  {c.disabled && <span className="text-xs text-muted-foreground">{c.disabled}</span>}
                </span>
                {c.keys?.[0] && <CommandShortcut>{c.keys[0]}</CommandShortcut>}
              </CommandItem>
            ))}
          </CommandGroup>
        </CommandList>
        <Separator />
        <p className="px-3 py-2 text-xs text-muted-foreground">Pages join the search as they are built.</p>
      </Command>
    </CommandDialog>
  )
}

const KEY_GROUPS: KeyGroup[] = ['Anywhere', 'Pages']

/** Extra rows of the keyboard map that are not commands. */
const EXTRA_KEYS: Array<{ label: string; keys: string[]; group: KeyGroup }> = [
  { label: 'Close the top menu, dialog or sheet', keys: ['Esc'], group: 'Anywhere' },
  { label: 'Move in the page list', keys: ['Up', 'Down', 'Home', 'End'], group: 'Anywhere' },
]

export function ShortcutsSheet({ commands }: { commands: AppCommand[] }) {
  const { overlay } = useShell()
  const [q, setQ] = useState('')
  const rows = useMemo(() => {
    const all = [...commands.filter((c) => c.keys && c.keyGroup).map((c) => ({ label: c.label, keys: [...c.keys!], group: c.keyGroup! })), ...EXTRA_KEYS]
    const n = q.trim().toLowerCase()
    return n ? all.filter((r) => r.label.toLowerCase().includes(n) || r.keys.some((k) => k.toLowerCase().includes(n))) : all
  }, [commands, q])
  return (
    <Sheet open={overlay === 'shortcuts'} onOpenChange={(o) => (o ? shell.open('shortcuts') : shell.close())}>
      <SheetContent className="data-[side=right]:w-[min(36rem,100vw)] data-[side=right]:sm:max-w-none">
        <SheetHeader>
          <SheetTitle>Keyboard shortcuts</SheetTitle>
          <SheetDescription>While a text box has the focus, letter keys type into it; Ctrl and F keys still work.</SheetDescription>
          <InputGroup>
            <InputGroupAddon>
              <SearchIcon />
            </InputGroupAddon>
            <InputGroupInput autoFocus placeholder="Filter shortcuts" aria-label="Filter shortcuts" value={q} onChange={(e) => setQ(e.target.value)} />
          </InputGroup>
        </SheetHeader>
        <ScrollArea className="min-h-0 flex-1 px-4">
          {rows.length === 0 && <EmptyState title="No shortcut matches" />}
          {KEY_GROUPS.map((g) => {
            const list = rows.filter((r) => r.group === g)
            if (!list.length) return null
            return (
              <Table key={g} className="mb-4">
                <TableHeader>
                  <TableRow>
                    <TableHead>{g}</TableHead>
                    <TableHead className="text-right">Keys</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {list.map((r) => (
                    <TableRow key={r.label}>
                      <TableCell className="whitespace-normal">{r.label}</TableCell>
                      <TableCell className="text-right">
                        <span className="inline-flex flex-wrap justify-end gap-1.5">
                          {r.keys.map((k) => (
                            <Keys key={k} keys={k} />
                          ))}
                        </span>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )
          })}
        </ScrollArea>
      </SheetContent>
    </Sheet>
  )
}

/** Seconds until the engine's next database check: it checks every `recheckSecs` after the last check. */
export function retryInSecs(now: number, lastCheck: number, recheckSecs: number): number {
  const passed = Math.max(0, Math.floor((now - lastCheck) / 1000))
  return recheckSecs - (passed % recheckSecs)
}

/**
 * Over the page while the database is lost: since when, that alerts are refused (so nothing trades), when it checks
 * again, and Retry now (decision 0023, picks 2 and 7).
 */
export function DatabaseBanner({ since, recheckSecs, className }: { since: string; recheckSecs: number; className?: string }) {
  const [now, setNow] = useState(() => Date.now())
  const [retriedAt, setRetriedAt] = useState(0)
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(id)
  }, [])
  const retry = () => {
    setRetriedAt(Date.now())
    setNow(Date.now())
    void engine.checkDatabaseNow().catch(() => undefined)
  }
  const secs = retryInSecs(now, Math.max(toMs(since), retriedAt), recheckSecs)
  return (
    <DangerAlert className={cn('w-auto', className)}>
      <CircleXIcon />
      <AlertTitle>Database not reachable since {fmtClock(since)}</AlertTitle>
      <AlertDescription>
        New alerts are refused until it is back, so nothing can be traded. Each refused alert is written to the app log.{' '}
        {/* the countdown is for the eye; a screen reader hears the rule once instead of a number every second */}
        <span aria-hidden="true">Retrying in {secs} s.</span>
        <span className="sr-only">It checks again every {recheckSecs} seconds.</span>
      </AlertDescription>
      <AlertAction>
        <Button size="sm" variant="outline" onClick={retry}>
          <RotateCwIcon data-icon="inline-start" />
          Retry now
        </Button>
      </AlertAction>
    </DangerAlert>
  )
}

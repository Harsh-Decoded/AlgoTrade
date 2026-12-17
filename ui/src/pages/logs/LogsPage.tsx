// Logs and alerts (brief ALG-8c A1 to E1; approved previews docs/design/screens/logs-and-alerts): one page for the whole
// app with four tabs. Alerts: every alert as it was raised (rule B3). Event log: one day's decisions and each one's whole
// chain (rules C1 to C3). App log: one day's log file (rule D1). Audit log: every audit entry (rule E1). A decision
// number elsewhere in the app opens its chain here ("/logs?decision=5092", rule C4); the bell's "All alerts" opens the
// Alerts tab and the Live log's "Open App log" the App log ("/logs?tab=alerts"). The tab and the filters are remembered
// on this PC. While the database is not reachable the rows stay, dimmed; the App log reads the files and keeps working.
import { useLocation, useNavigate } from '@tanstack/react-router'
import { useCallback, useEffect, useRef, useState } from 'react'
import { Card } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ModeBadge } from '@/components/app/badges'
import { PageHeader } from '@/components/app/data'
import { DatabaseDown, dayOptions, isBoolean, useScreenPrefs } from '@/components/app/records'
import { ErrorState } from '@/components/app/states'
import { useDebounced } from '@/hooks/use-debounced'
import { useToday } from '@/hooks/use-today'
import { useHealth } from '@/lib/engine/health'
import { useAlerts, useAppLog, useAudit, useBell, useChain, useDecisions, useSeenThrough } from '@/lib/engine/logs'
import { useRuns } from '@/lib/engine/runs'
import type { AlertsQuery, AuditActor, AuditKind, AuditQuery, DecisionsQuery, LevelFilter, LogQuery, RunCard, RunName } from '@/lib/engine/types'
import { istDay } from '@/lib/format'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'
import { AlertsTab, type AlertsFilter, type AlertsTabProps } from './alerts'
import { AppLogTab, type AppLogTabProps } from './appLog'
import { AuditTab, type AuditTabProps } from './audit'
import { EventLogTab, type EventLogTabProps } from './eventLog'
import { AUDIT_KINDS, LEVEL_FILTERS, newWords } from './logWords'

export type LogsTab = 'alerts' | 'events' | 'app' | 'audit'

const TABS: readonly LogsTab[] = ['alerts', 'events', 'app', 'audit']

/** The page's address: its tab, and a decision number to open in the Event log. */
export const LOGS_PATH: string = '/logs'

/** A link to this page from elsewhere: "/logs?decision=5092" opens that chain, "/logs?tab=app" a tab; null for neither. */
export function logsLink(search: Record<string, unknown>): { tab: LogsTab; decisionId: number | null } | null {
  const raw = search.decision
  const decisionId = typeof raw === 'number' && Number.isSafeInteger(raw) && raw > 0 ? raw : typeof raw === 'string' && /^\d{1,15}$/.test(raw) ? Number(raw) : null
  if (decisionId !== null) return { tab: 'events', decisionId }
  const tab = search.tab
  return typeof tab === 'string' && (TABS as readonly string[]).includes(tab) ? { tab: tab as LogsTab, decisionId: null } : null
}

/** A day picker's days: the weekdays from the first record to today (newest first), with the day shown among them. */
export function pickerDays(firstAt: string | null | undefined, today: string, shown: string | null): string[] {
  const days = dayOptions(firstAt ? istDay(firstAt) : null, today)
  if (shown === null || days.includes(shown)) return days
  return [...days, shown].sort((a, b) => (a < b ? 1 : a > b ? -1 : 0))
}

/** The runs as the filters and the log lines name them: every run, stopped ones too (their records stay). */
const runNames = (runs: RunCard[]): RunName[] =>
  runs.map((run) => ({ run_id: run.run_id, run_number: run.run_number, label: run.label, instrument: run.instrument, stopped: run.status === 'stopped', mode: run.mode }))

export type LogsScreenProps = {
  tab: LogsTab
  /** the alerts the bell has not shown yet, and whether one of them is urgent (rule B2) */
  unseen: number
  urgent: boolean
  dbDown: boolean
  dbSince: string | null
  alerts: AlertsTabProps & { error: unknown; onRetry: () => void }
  events: EventLogTabProps
  app: AppLogTabProps
  audit: AuditTabProps
  onTab: (tab: LogsTab) => void
}

function TabLoading() {
  return (
    <div className="flex flex-col gap-3 px-4 pb-4" aria-busy="true" aria-label="Loading">
      {[96, 88, 92, 60, 94, 86].map((w) => (
        <Skeleton key={w} className="h-3" style={{ width: `${w}%` }} />
      ))}
    </div>
  )
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function LogsScreen(props: LogsScreenProps) {
  const { tab, unseen, urgent, dbDown, dbSince, alerts } = props
  // The App log reads the files: it is not dimmed while the database is away.
  const dimmed = (which: LogsTab) => cn('pt-3', dbDown && which !== 'app' && 'opacity-60')
  return (
    <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-4 p-4">
      <PageHeader
        title="Logs and alerts"
        description="Alerts, the whole chain of every decision, the app log and the audit log, for the whole app. Times IST."
        actions={<ModeBadge mode="paper" />}
      />
      {dbDown && (
        <DatabaseDown
          since={dbSince}
          body="The rows stay, dimmed. Alerts raised meanwhile still pop up and go to the desktop, and are written to the app log. The App log and the Live log keep working."
        />
      )}
      <Card className="gap-0 pt-1 pb-0">
        <Tabs value={tab} onValueChange={(value) => props.onTab(value as LogsTab)} className="gap-0">
          <TabsList variant="line" className="w-full justify-start border-b px-3">
            <TabsTrigger value="alerts" className="flex-none">
              Alerts
              {unseen > 0 && (
                <span className={cn('rounded-full px-1.5 text-[10.5px] font-medium', urgent ? 'bg-destructive/12 text-destructive' : 'bg-warning/15 text-warning')}>{newWords(unseen)}</span>
              )}
            </TabsTrigger>
            <TabsTrigger value="events" className="flex-none">
              Event log
            </TabsTrigger>
            <TabsTrigger value="app" className="flex-none">
              App log
            </TabsTrigger>
            <TabsTrigger value="audit" className="flex-none">
              Audit log
            </TabsTrigger>
          </TabsList>
          <TabsContent value="alerts" className={dimmed('alerts')}>
            {!alerts.page && (alerts.error === null || alerts.error === undefined) && <TabLoading />}
            {!alerts.page && alerts.error !== null && alerts.error !== undefined && (
              <ErrorState error={alerts.error} what="Could not read the alerts" onRetry={alerts.onRetry} className="mx-4 mb-4 w-auto" />
            )}
            <AlertsTab {...alerts} />
          </TabsContent>
          <TabsContent value="events" className={dimmed('events')}>
            <EventLogTab {...props.events} />
          </TabsContent>
          <TabsContent value="app" className={dimmed('app')}>
            <AppLogTab {...props.app} />
          </TabsContent>
          <TabsContent value="audit" className={dimmed('audit')}>
            <AuditTab {...props.audit} />
          </TabsContent>
        </Tabs>
      </Card>
    </div>
  )
}

/** A link from elsewhere is taken once, after the render that shows it, and the address is cleared (as Orders takes one). */
function useLogsLink(onLink: (link: { tab: LogsTab; decisionId: number | null }) => void) {
  const navigate = useNavigate()
  const search = useLocation({ select: (l) => l.search as Record<string, unknown> })
  const link = logsLink(search)
  const key = link ? `${link.tab}/${link.decisionId ?? ''}` : null
  const taken = useRef<string | null>(null)
  useEffect(() => {
    if (key === null || link === null) {
      taken.current = null
      return
    }
    if (taken.current === key) return
    taken.current = key
    onLink(link)
    void navigate({ to: LOGS_PATH, search: {}, replace: true })
  }, [key, link, onLink, navigate])
}

const ALERT_FILTERS: readonly AlertsFilter[] = ['all', 'error', 'warning']
const LEVELS: readonly LevelFilter[] = LEVEL_FILTERS.map((f) => f.value)
const ACTORS: readonly AuditActor[] = ['operator', 'system', 'tradingview']
const KINDS: readonly AuditKind[] = AUDIT_KINDS.map((k) => k.value)
const oneOf =
  <T,>(values: readonly T[]) =>
  (v: unknown) =>
    (values as readonly unknown[]).includes(v)
const oneOfOrNone =
  <T,>(values: readonly T[]) =>
  (v: unknown) =>
    v === null || (values as readonly unknown[]).includes(v)

const PREFS = {
  tab: 'alerts' as LogsTab,
  alertFilter: 'all' as AlertsFilter,
  runId: null as string | null,
  showAll: false,
  level: 'info_and_up' as LevelFilter,
  who: null as AuditActor | null,
  kind: null as AuditKind | null,
}
const VALID = {
  tab: oneOf(TABS),
  alertFilter: oneOf(ALERT_FILTERS),
  runId: (v: unknown) => v === null || typeof v === 'string',
  showAll: isBoolean,
  level: oneOf(LEVELS),
  who: oneOfOrNone(ACTORS),
  kind: oneOfOrNone(KINDS),
}

/** The search waits for the typing to pause before it reads the file again. */
const SEARCH_PAUSE_MS = 300

/** The Event log's day, its picked decision and its page (a page belongs to the day it was turned on). */
type EventsView = { day: string | null; picked: number | null; page: number; pageDay: string | null }

export function LogsPage() {
  const today = useToday()
  const health = useHealth()
  const [prefs, setPrefs] = useScreenPrefs('logs', PREFS, VALID)
  const tab = prefs.tab
  const allRuns = useRuns((p) => p.runs).data
  const runs = runNames(allRuns ?? [])
  const runId = prefs.runId && runs.some((r) => r.run_id === prefs.runId) ? prefs.runId : null

  // Alerts (rule B3); the bell's count of unseen ones shows on the tab.
  const [seen] = useSeenThrough()
  const bell = useBell(seen)
  const [alertPage, setAlertPage] = useState(0)
  const alertsQuery: AlertsQuery = { ...(prefs.alertFilter !== 'all' ? { level: prefs.alertFilter } : {}), page: alertPage }
  const alerts = useAlerts(alertsQuery)

  // Event log (rules C1 to C3). A decision picked by its number (a link, the box, a chain's link) shows its own day.
  const [events, setEvents] = useState<EventsView>({ day: null, picked: null, page: 0, pageDay: null })
  const pickedChain = useChain(tab === 'events' ? events.picked : null)
  const chainDay = pickedChain.data && pickedChain.data.line.decision_id === events.picked ? istDay(pickedChain.data.line.at) : null
  const listDay = chainDay ?? events.day ?? today
  const listPage = events.pageDay === listDay ? events.page : 0
  const decisionsQuery: DecisionsQuery | null = tab === 'events' ? { day: listDay, ...(runId ? { runId } : {}), showAll: prefs.showAll, page: listPage } : null
  const decisions = useDecisions(decisionsQuery)
  const newest = events.picked === null ? (decisions.data?.rows[0]?.decision_id ?? null) : null
  const newestChain = useChain(tab === 'events' ? newest : null)
  const chain = events.picked !== null ? pickedChain : newestChain
  const picked = events.picked ?? newest

  // App log (rule D1): one day's file, a page at a time from its end; "Older" goes on from where the page stopped.
  const [appDay, setAppDay] = useState<string | null>(null)
  const [typed, setTyped] = useState('')
  const search = useDebounced(typed.trim(), SEARCH_PAUSE_MS)
  const [befores, setBefores] = useState<number[]>([])
  const before = befores.at(-1)
  const appQuery: LogQuery | null =
    tab === 'app' ? { ...(appDay ? { day: appDay } : {}), level: prefs.level, ...(search ? { search } : {}), ...(before !== undefined ? { before } : {}) } : null
  const appLog = useAppLog(appQuery)

  // Audit log (rule E1): today unless a day or all days was picked.
  const [auditDay, setAuditDay] = useState<string | null | undefined>(undefined)
  const [auditPage, setAuditPage] = useState(0)
  const auditShown = auditDay === undefined ? today : auditDay
  const auditQuery: AuditQuery | null =
    tab === 'audit'
      ? { ...(auditShown === null ? { allDays: true } : { day: auditShown }), ...(prefs.who ? { who: prefs.who } : {}), ...(prefs.kind ? { kind: prefs.kind } : {}), page: auditPage }
      : null
  const audit = useAudit(auditQuery)

  const showChain = useCallback(
    (decisionId: number) => {
      setPrefs({ tab: 'events' })
      setEvents((e) => ({ ...e, picked: decisionId }))
    },
    [setPrefs],
  )
  useLogsLink(
    useCallback(
      (link: { tab: LogsTab; decisionId: number | null }) => {
        if (link.decisionId !== null) showChain(link.decisionId)
        else setPrefs({ tab: link.tab })
      },
      [showChain, setPrefs],
    ),
  )

  const dbDown = health?.database.state === 'down'
  const open = (href: string) => workspace.openLink(href)
  return (
    <LogsScreen
      tab={tab}
      unseen={bell.data?.unseen ?? 0}
      urgent={bell.data?.urgent ?? false}
      dbDown={dbDown}
      dbSince={health?.database.state === 'down' ? health.database.since : null}
      onTab={(next) => setPrefs({ tab: next })}
      alerts={{
        ...(alerts.data ? { page: alerts.data } : {}),
        error: alerts.error,
        filter: prefs.alertFilter,
        today,
        onFilter: (filter) => {
          setPrefs({ alertFilter: filter })
          setAlertPage(0)
        },
        onPage: setAlertPage,
        onLink: open,
        onRetry: () => void alerts.refetch(),
      }}
      events={{
        ...(decisions.data ? { page: decisions.data } : {}),
        listError: decisions.error,
        ...(chain.data ? { chain: chain.data } : {}),
        chainError: chain.error,
        picked,
        day: listDay,
        days: pickerDays(decisions.data?.first_at, today, listDay),
        today,
        runs,
        runId,
        showAll: prefs.showAll,
        onDay: (day) => setEvents({ day: day === today ? null : day, picked: null, page: 0, pageDay: day }),
        onRun: (next) => {
          setPrefs({ runId: next })
          setEvents((e) => ({ ...e, picked: null, page: 0 }))
        },
        onShowAll: (showAll) => {
          setPrefs({ showAll })
          setEvents((e) => ({ ...e, page: 0 }))
        },
        // The list stays on its day while the picked chain is read; a decision of another day then brings its own.
        onPick: (decisionId) => setEvents((e) => ({ ...e, day: listDay === today ? null : listDay, picked: decisionId })),
        onPage: (page) => setEvents((e) => ({ ...e, page, pageDay: listDay })),
        onLink: open,
        onOrders: (decisionId, day, run) => workspace.openLink(`/orders?day=${day}&decision=${decisionId}${run ? `&run=${run}` : ''}`),
        onRetry: () => void decisions.refetch(),
        onRetryChain: () => void chain.refetch(),
      }}
      app={{
        ...(appLog.data ? { page: appLog.data } : {}),
        error: appLog.error,
        day: appDay,
        today,
        level: prefs.level,
        search: typed,
        pageIndex: befores.length,
        runs,
        onDay: (day) => {
          setAppDay(day === today ? null : day)
          setBefores([])
        },
        onLevel: (level) => {
          setPrefs({ level })
          setBefores([])
        },
        onSearch: (text) => {
          setTyped(text)
          setBefores([])
        },
        onNewer: () => setBefores((b) => b.slice(0, -1)),
        onOlder: (next) => setBefores((b) => [...b, next]),
        onChain: showChain,
        onRetry: () => void appLog.refetch(),
      }}
      audit={{
        page: audit.data,
        error: audit.error,
        day: auditShown,
        days: pickerDays(audit.data?.first_at, today, auditShown),
        today,
        who: prefs.who,
        kind: prefs.kind,
        onDay: (day) => {
          setAuditDay(day === today ? undefined : day)
          setAuditPage(0)
        },
        onWho: (who) => {
          setPrefs({ who })
          setAuditPage(0)
        },
        onKind: (kind) => {
          setPrefs({ kind })
          setAuditPage(0)
        },
        onPage: setAuditPage,
        onChain: showChain,
        onRetry: () => void audit.refetch(),
      }}
    />
  )
}

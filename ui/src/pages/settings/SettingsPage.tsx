// Settings (brief ALG-8c F1 to F5; approved preview docs/design/screens/settings): how this copy works, read-only, with
// where each thing is changed. The trading mode (F1; brief ALG-9: whether live trading is on, and that the header's
// Live switch turns it on and off); the defaults new runs start from, the
// plan's values (F2); how alerts reach you, with "Try an alert" (F3, K-21); where the logs and records are and the log
// level from the settings file (F4); and About this copy (F5).
import { useState } from 'react'
import { ArrowUpRightIcon, BellIcon, BellRingIcon, CheckIcon, CirclePlusIcon, CopyIcon, FolderOpenIcon, HourglassIcon, MailIcon, MonitorIcon, type LucideIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { AboutDetails } from '@/components/app/about'
import { ModeBadge } from '@/components/app/badges'
import { KeyValues, PageHeader } from '@/components/app/data'
import { PLAN_DEFAULTS } from '@/components/app/runFields'
import { useNow } from '@/hooks/use-now'
import { useToday } from '@/hooks/use-today'
import { copyText } from '@/lib/clipboard'
import { engine } from '@/lib/engine/api'
import { useAppState } from '@/lib/engine/app'
import { useBell, useSeenThrough } from '@/lib/engine/logs'
import { useRuns } from '@/lib/engine/runs'
import { useStrategies } from '@/lib/engine/strategies'
import type { About, StrategyView } from '@/lib/engine/types'
import { fmtShortDate, fmtTime, istDay } from '@/lib/format'
import { toast } from '@/lib/toast'
import { workspace } from '@/workspace/controller'
import { missingSignalWords, testAlertState, testNote, waitingWords, type TestAlertState } from './settingsWords'

const Mono = ({ children }: { children: string }) => <span className="font-mono">{children}</span>

/** One way alerts reach you: an icon, what, and how. */
function Channel({ icon: Icon, what, how }: { icon: LucideIcon; what: string; how: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[1.125rem_minmax(0,1fr)_minmax(0,0.9fr)] items-start gap-2.5 border-t py-2 first:border-t-0 first:pt-0">
      <Icon aria-hidden="true" className="mt-px size-[15px] text-muted-foreground" />
      <div>{what}</div>
      <div className="text-muted-foreground">{how}</div>
    </div>
  )
}

/** The log folder with Copy and Open folder. */
function LogFolder({ path, onOpenFolder }: { path: string; onOpenFolder: () => void }) {
  const [copied, setCopied] = useState(false)
  return (
    <>
      <Mono>{path}</Mono>
      <Button
        size="xs"
        variant="outline"
        onClick={() => {
          if (copyText(path)) {
            setCopied(true)
            setTimeout(() => setCopied(false), 2000)
          }
        }}
      >
        {copied ? <CheckIcon data-icon="inline-start" /> : <CopyIcon data-icon="inline-start" />}
        {copied ? 'Copied' : 'Copy'}
      </Button>
      <Button size="xs" variant="outline" onClick={onOpenFolder}>
        <FolderOpenIcon data-icon="inline-start" />
        Open folder
      </Button>
    </>
  )
}

export type SettingsScreenProps = {
  /** null before the engine runs */
  about: About | null
  strategies: StrategyView[] | undefined
  today: string
  test: TestAlertState
  onTry: () => void
  onOpen: (path: string) => void
  onOpenFolder: () => void
  /** the header's Live switch (brief ALG-9 A1); off until the runs are read */
  liveSwitch?: { on: boolean; since: string | null }
}

/** "Live trading is on since 09:58" today, "… since Wed 16 Dec 09:58:00" another day. */
function sinceWords(since: string | null, today: string): string {
  if (!since) return ''
  return istDay(since) === today ? ` since ${fmtTime(since)}` : ` since ${fmtShortDate(istDay(since))} ${fmtTime(since)}`
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function SettingsScreen({ about, strategies, today, test, onTry, onOpen, onOpenFolder, liveSwitch }: SettingsScreenProps) {
  const d = PLAN_DEFAULTS
  const live = liveSwitch?.on ?? false
  return (
    <div className="mx-auto flex w-full max-w-[1440px] flex-col gap-4 p-4">
      <PageHeader
        title="Settings"
        description="How this copy works: the trading mode, what new runs start from, how alerts reach you, and where the logs and records are."
        actions={<ModeBadge mode={live ? 'live' : 'paper'} />}
      />
      <div className="grid items-start gap-4 lg:grid-cols-2">
        <div className="flex min-w-0 flex-col gap-4">
          <Card className="gap-3">
            <CardHeader>
              <CardTitle>Trading mode</CardTitle>
              <CardDescription>{live ? `Live trading is on${sinceWords(liveSwitch?.since ?? null, today)}` : 'Paper only: live trading is off'}</CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-3">
              <div className="flex items-center gap-3.5">
                <ModeBadge mode={live ? 'live' : 'paper'} className="h-8.5 px-4 text-sm" />
                <div>
                  {live
                    ? 'Runs you made Live send real orders to the broker, each with its account’s algo ID; paper runs keep trading in the paper ledger.'
                    : 'Every order is simulated in the paper ledger on live prices; none goes to the broker.'}
                </div>
              </div>
              <p className="text-muted-foreground">
                The Live switch in the header, left of the bell, turns live trading on and off. With it on, a run goes live from New strategy run or Modify, and every live action
                says LIVE in its confirmation.
              </p>
            </CardContent>
            <CardFooter className="gap-2">
              <Button size="sm" variant="outline" onClick={() => onOpen('/paper')}>
                <ArrowUpRightIcon data-icon="inline-start" />
                Paper trading
              </Button>
            </CardFooter>
          </Card>

          <Card className="gap-3 pb-0">
            <CardHeader>
              <CardTitle>Alerts</CardTitle>
              <CardDescription>How alerts reach you</CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col">
              <Channel icon={BellIcon} what="In the app: a pop-up, and the bell keeps them (Logs and alerts)" how={<b className="font-medium text-foreground">Always</b>} />
              <Channel
                icon={MonitorIcon}
                what="On the desktop, while this window is not in front"
                how={
                  <>
                    <b className="font-medium text-foreground">On</b> · can be turned off for the app in this computer’s notification settings
                  </>
                }
              />
              <Channel icon={MailIcon} what="Other channels, such as Telegram or email" how="Later" />
            </CardContent>
            <div className="flex items-start gap-3 border-t px-4 pt-2.5 pb-3.5">
              {test.kind === 'waiting' ? (
                <Button size="sm" variant="outline" disabled className="flex-none">
                  <HourglassIcon data-icon="inline-start" />
                  {waitingWords(test.seconds)}
                </Button>
              ) : (
                <Button size="sm" variant="outline" className="flex-none" onClick={onTry}>
                  <BellRingIcon data-icon="inline-start" />
                  Try an alert
                </Button>
              )}
              <span className="text-xs leading-[1.45] text-muted-foreground" aria-live="polite">
                {testNote(test)}
              </span>
            </div>
          </Card>

          <Card className="gap-3">
            <CardHeader>
              <CardTitle>About this copy</CardTitle>
            </CardHeader>
            <CardContent>
              <AboutDetails />
            </CardContent>
          </Card>
        </div>

        <div className="flex min-w-0 flex-col gap-4">
          <Card className="gap-3">
            <CardHeader>
              <CardTitle>Defaults for new runs</CardTitle>
              <CardDescription>The plan’s values. New strategy run starts from them, and each run can change them there or with Modify (plan p.17).</CardDescription>
            </CardHeader>
            <KeyValues
              rows={[
                {
                  name: 'At start',
                  value: (
                    <span>
                      Enter the strategy’s current side at once: <b className="font-medium">{d.startSetting === 'enter_at_once' ? 'On' : 'Off'}</b>
                    </span>
                  ),
                },
                {
                  name: 'Overnight hedge',
                  value: (
                    <span>
                      <b className="font-medium">{d.hedgeOn ? 'On' : 'Off'}</b> · {Number(d.hedgeDistance)}% from spot · bought <Mono>{d.hedgeBuyAt}</Mono> · sold <Mono>{d.hedgeSellAt}</Mono>
                    </span>
                  ),
                },
                { name: 'Expiry day roll', value: <Mono>{d.rollAt}</Mono> },
                { name: 'Missing signals', value: missingSignalWords(strategies) },
                { name: 'Quantity, max loss', value: 'Chosen for each run' },
              ]}
            />
            <CardFooter className="gap-2">
              <Button size="sm" variant="outline" onClick={() => onOpen('/new-run')}>
                <CirclePlusIcon data-icon="inline-start" />
                New strategy run
              </Button>
              <Button size="sm" variant="outline" onClick={() => onOpen('/strategies')}>
                <ArrowUpRightIcon data-icon="inline-start" />
                Strategies
              </Button>
            </CardFooter>
          </Card>

          <Card className="gap-3">
            <CardHeader>
              <CardTitle>Logs and records</CardTitle>
              <CardDescription>Where the app writes, and what it keeps</CardDescription>
            </CardHeader>
            <KeyValues
              rows={[
                { name: 'Log folder', value: about ? <LogFolder path={about.log_folder} onOpenFolder={onOpenFolder} /> : '—' },
                {
                  name: 'Files',
                  value: (
                    <span>
                      One a day (IST), such as <Mono>{`app.${today}.log`}</Mono>: one line per event, with secret codes, keys and tokens removed
                    </span>
                  ),
                },
                {
                  name: 'Level',
                  value: (
                    <span>
                      <Mono>{about?.log_level ?? '—'}</Mono>, from the settings file, read at start-up
                    </span>
                  ),
                },
                { name: 'Database', value: 'Alerts, messages, decisions, order plans, orders, fills, run events and the audit log' },
                { name: 'Deleting', value: 'Nothing is deleted until you decide how long records are kept (Q-3)' },
              ]}
            />
            <CardFooter className="gap-2">
              <Button size="sm" variant="outline" onClick={() => onOpen('/logs')}>
                <ArrowUpRightIcon data-icon="inline-start" />
                Logs and alerts
              </Button>
            </CardFooter>
          </Card>
        </div>
      </div>
    </div>
  )
}

/** A test alert asked for: when it comes, and the newest alert kept before it (the test is the next one marked Test). */
type Asked = { comesAt: string; afterId: number }

export function SettingsPage() {
  const app = useAppState()
  const today = useToday()
  const strategies = useStrategies().data?.strategies
  const [seen] = useSeenThrough()
  const bell = useBell(seen)
  const liveSwitch = useRuns((p) => p.live_switch).data
  const [asked, setAsked] = useState<Asked | null>(null)
  const came = asked ? (bell.data?.newest.find((a) => a.test && a.notice_id > asked.afterId) ?? null) : null
  const now = useNow(asked && !came ? 250 : 60_000)
  const test = testAlertState(asked, came?.at ?? null, now)
  const tryAlert = () => {
    const afterId = bell.data?.newest[0]?.notice_id ?? 0
    engine
      .tryAlert()
      .then((t) => setAsked({ comesAt: t.comes_at, afterId }))
      .catch((e: unknown) => toast.push({ tone: 'bad', title: 'Could not ask for a test alert', body: e instanceof Error ? e.message : String(e) }))
  }
  return (
    <SettingsScreen
      about={app?.state === 'running' ? app.about : null}
      strategies={strategies}
      today={today}
      test={test}
      onTry={tryAlert}
      onOpen={(path) => workspace.open(path)}
      liveSwitch={liveSwitch}
      onOpenFolder={() =>
        void engine.openLogFolder().catch((e: unknown) => toast.push({ tone: 'bad', title: 'Could not open the log folder', body: e instanceof Error ? e.message : String(e) }))
      }
    />
  )
}

// The TradingView alerts screen's Setup tab (brief ALG-7 part 7b, approved preview docs/design/screens/tradingview-alerts):
// the alert address with its state in one word; the six set-up steps (rules F1-F7), of which this PC checks the domain
// and the port, Let's Encrypt's check proves the router and the firewall, and TradingView's first message the rest; the
// certificate (rules F4, F8); the allowed senders (rule F5); what is checked on every message (rules C1-C9); and each
// strategy with Copy for its secret code (dots on the screen, rule A10). Nothing here trades (rule G1).
import { useId, useState, type FormEvent, type ReactNode } from 'react'
import {
  ArrowRightIcon,
  CheckIcon,
  CircleCheckIcon,
  CircleDashedIcon,
  CircleXIcon,
  CopyIcon,
  ExternalLinkIcon,
  LockIcon,
  PencilIcon,
  RefreshCwIcon,
  ShieldCheckIcon,
  TriangleAlertIcon,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import {
  addressBig,
  accountWords,
  certificateStep,
  checksFreeWords,
  domainStep,
  portStep,
  privateKeyWords,
  provedStep,
  renewalLine,
  routerTarget,
  sendersNote,
  shortDateMinute,
  tradingViewStep,
  validWords,
  type Big,
  type MarketWhen,
  type StepTone,
} from '@/components/app/alertWords'
import { StatusBadge } from '@/components/app/badges'
import { KeyValues } from '@/components/app/data'
import { Checkbox } from '@/components/app/form'
import type { LightTone } from '@/components/app/lights'
import { RefusalAlert, refusalOf, type Refusal } from '@/components/app/refusal'
import { ErrorState } from '@/components/app/states'
import { InfoNote } from '@/components/app/text'
import { brand } from '@/lib/brand'
import { EngineError } from '@/lib/engine/api'
import type { AlertAddressStatus, AlertAddressView, StrategiesView, StrategyView } from '@/lib/engine/types'
import { fmtTime, istDay } from '@/lib/format'
import { cn } from '@/lib/utils'

/** Sixteen dots: a secret code is never on the screen (rule A10). */
const DOTS = '••••••••••••••••'

/** What the Setup tab asks of the page. The ones that return a promise reject with the engine's refusal. */
export type SetupActions = {
  copy: (text: string, what: string) => void
  /** steps 1 and 2 (rules F1, F3) */
  save: (domain: string, port: number) => Promise<void>
  checkAgain: () => Promise<void>
  /** step 5; `agreed` once, before the Let's Encrypt account is made (rule F4) */
  getCertificate: (agreed: boolean) => Promise<void>
  renew: () => Promise<void>
  cancel: () => Promise<void>
  /** Let's Encrypt's Subscriber Agreement, in the computer's browser */
  openTerms: () => void
  editSenders: () => void
  copySecret: (strategy: StrategyView) => void
  openStrategies: () => void
}

const ICON = { ok: CircleCheckIcon, warn: TriangleAlertIcon, bad: CircleXIcon, off: CircleDashedIcon } as const
const COLOUR: Record<LightTone, string> = { ok: 'text-success', warn: 'text-warning', bad: 'text-destructive', off: 'text-muted-foreground' }
/** A step's mark in words, for screen readers (the mark is also its shape and colour, standard 17.7). */
const MARK_WORD: Record<StepTone, string> = { ok: 'Done', warn: 'Needs a look', bad: 'Failed', off: 'Not yet', run: 'Under way' }

/** The alert address's state in one word on its tone, announced when it changes. */
function BigState({ big }: { big: Big }) {
  const Icon = ICON[big.tone]
  return (
    <span role="status" data-tone={big.tone} className={cn('inline-flex items-center gap-1.5 font-medium whitespace-nowrap', COLOUR[big.tone])}>
      <Icon aria-hidden="true" className="size-4.5" />
      {big.word}
    </span>
  )
}

export function AddressCard({ status, when, onCopy }: { status: AlertAddressStatus; when: MarketWhen; onCopy: (url: string) => void }) {
  const big = addressBig(status, when)
  const url = status.address
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Alert address</CardTitle>
        <CardDescription>Paste it into the Webhook URL of every TradingView alert. Each strategy’s secret code goes into its script’s settings (below and on Strategies).</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-3">
          {url ? (
            <span className="flex h-9 min-w-[360px] flex-1 items-center gap-1.5 rounded-md border bg-card pr-1 pl-3 text-sm">
              <span className="min-w-0 flex-1 truncate font-mono">{url}</span>
              <Button variant="ghost" aria-label="Copy the alert address" onClick={() => onCopy(url)}>
                <CopyIcon data-icon="inline-start" />
                Copy
              </Button>
            </span>
          ) : (
            <span className="flex h-9 min-w-[360px] flex-1 items-center rounded-md border bg-muted pl-3 text-sm text-muted-foreground">
              <span className="truncate font-mono">https://your-alert-domain/hooks/tradingview</span>
              <span className="sr-only">: no alert address yet</span>
            </span>
          )}
          <BigState big={big} />
        </div>
        <p className="text-muted-foreground">{big.note}</p>
      </CardContent>
    </Card>
  )
}

function StepMark({ tone }: { tone: StepTone }) {
  if (tone === 'run') return <Spinner aria-label={MARK_WORD.run} className="mt-0.5 size-4 text-primary" />
  const Icon = ICON[tone]
  return (
    <span role="img" aria-label={MARK_WORD[tone]} data-tone={tone} className="flex">
      <Icon aria-hidden="true" className={cn('mt-px size-4.5', COLOUR[tone])} />
    </span>
  )
}

/** One set-up step: its mark, its name, what it says (the main line, then the muted lines) and its button. */
function Step({ tone, name, children, action }: { tone: StepTone; name: string; children: ReactNode; action?: ReactNode }) {
  return (
    <li className="grid grid-cols-[22px_150px_minmax(0,1fr)_auto] items-start gap-x-3 gap-y-1 border-t px-4 py-2.5 first:border-t-0">
      <StepMark tone={tone} />
      <span className="font-medium">{name}</span>
      <div className="flex min-w-0 flex-col gap-0.5">{children}</div>
      <div className="flex items-center gap-1.5">{action}</div>
    </li>
  )
}

const Sub = ({ children, className }: { children: ReactNode; className?: string }) => <span className={cn('text-muted-foreground', className)}>{children}</span>
const Mono = ({ children }: { children: ReactNode }) => <span className="font-mono">{children}</span>

type Busy = 'save' | 'check' | 'get' | 'renew' | 'cancel'
type FieldErrors = { domain?: string; port?: string }
const NOT_EDITING = { domain: false, port: false }

/** A refused action, shown where it was asked: under the domain and port, or in step 5. */
type StepsRefusal = { at: 'address' | 'certificate'; refusal: Refusal }

/** "8443" → 8443; anything but a whole number → null. */
const portNumber = (text: string): number | null => (/^\d{1,5}$/.test(text.trim()) ? Number(text.trim()) : null)

/** The six steps, with the domain and port typed in place (Save; Change once saved) and the certificate's button. */
export function StepsCard({ view, when, stale, actions }: { view: AlertAddressView; when: MarketWhen; stale: boolean; actions: SetupActions }) {
  const s = view.status
  const formId = useId()
  const fresh = s.state.state === 'not_set'
  const [editing, setEditing] = useState(NOT_EDITING)
  const [domain, setDomain] = useState(s.domain ?? '')
  const [port, setPort] = useState(String(s.port ?? view.suggested_port))
  const [errors, setErrors] = useState<FieldErrors>({})
  const [refusal, setRefusal] = useState<StepsRefusal | null>(null)
  const [agreed, setAgreed] = useState(false)
  const [busy, setBusy] = useState<Busy | null>(null)
  const typingDomain = fresh || editing.domain
  const typingPort = fresh || editing.port
  const changing = editing.domain || editing.port
  const locked = stale || busy !== null

  const run = async (what: Busy, action: () => Promise<void>, at: StepsRefusal['at']) => {
    setBusy(what)
    setRefusal(null)
    try {
      await action()
    } catch (error) {
      setRefusal({ at, refusal: refusalOf(error) })
    } finally {
      setBusy(null)
    }
  }

  const save = async (event?: FormEvent) => {
    event?.preventDefault()
    if (locked) return
    const name = typingDomain ? domain.trim() : (s.domain ?? '')
    const number = typingPort ? portNumber(port) : s.port
    const found: FieldErrors = {}
    if (!name) found.domain = 'Type the alert domain, such as alerts.yourdomain.example.'
    if (number === null) found.port = 'Type a port number from 1024 to 65535.'
    setErrors(found)
    if (found.domain || found.port || number === null) return
    setBusy('save')
    setRefusal(null)
    try {
      await actions.save(name, number)
      setEditing(NOT_EDITING)
    } catch (error) {
      const code = error instanceof EngineError ? error.problem.code : null
      if (code === 'alert_address.invalid_domain') setErrors({ domain: (error as EngineError).problem.detail })
      else if (code === 'alert_address.invalid_port' || code === 'alert_address.port_in_use') setErrors({ port: (error as EngineError).problem.detail })
      else setRefusal({ at: 'address', refusal: refusalOf(error) })
    } finally {
      setBusy(null)
    }
  }
  const change = (field: keyof typeof NOT_EDITING) => {
    if (field === 'domain') setDomain(s.domain ?? '')
    else setPort(String(s.port ?? view.suggested_port))
    setErrors({})
    setRefusal(null)
    setEditing({ ...editing, [field]: true })
  }
  const stopChanging = () => {
    setEditing(NOT_EDITING)
    setErrors({})
    setRefusal(null)
  }

  const shownPort = (typingPort ? portNumber(port) : null) ?? s.port ?? view.suggested_port
  const changeButton = (field: keyof typeof NOT_EDITING, what: string) =>
    !fresh &&
    !editing[field] && (
      <Button size="sm" variant="outline" aria-label={`Change the ${what}`} disabled={locked || !!s.getting} onClick={() => change(field)}>
        <PencilIcon data-icon="inline-start" />
        Change
      </Button>
    )

  const dns = domainStep(view.dns)
  const portWords = portStep(view, when.today)
  const router = provedStep(view, 'router')
  const firewall = provedStep(view, 'firewall')
  const cert = certificateStep(view, when.today)
  const limit = checksFreeWords(view, when.today)
  const tv = tradingViewStep(view, when)

  const aside = fresh ? (
    <Button size="sm" type="submit" form={formId} disabled={locked}>
      {busy === 'save' ? <Spinner data-icon="inline-start" /> : <CheckIcon data-icon="inline-start" />}
      Save
    </Button>
  ) : changing ? (
    <span className="flex items-center gap-1.5">
      <Button size="sm" variant="outline" disabled={busy === 'save'} onClick={stopChanging}>
        Cancel
      </Button>
      <Button size="sm" type="submit" form={formId} disabled={locked}>
        {busy === 'save' ? <Spinner data-icon="inline-start" /> : <CheckIcon data-icon="inline-start" />}
        Save
      </Button>
    </span>
  ) : (
    <Button size="sm" variant="outline" disabled={locked} onClick={() => void run('check', actions.checkAgain, 'address')}>
      {busy === 'check' ? <Spinner data-icon="inline-start" /> : <RefreshCwIcon data-icon="inline-start" />}
      Check again
    </Button>
  )

  const certButton = (() => {
    switch (cert.action) {
      case 'get':
        return (
          <Button
            size="sm"
            disabled={locked || (cert.agreement && !agreed) || !!limit}
            title={cert.agreement && !agreed ? 'Agree to Let’s Encrypt’s Subscriber Agreement first' : undefined}
            onClick={() => void run('get', () => actions.getCertificate(cert.agreement && agreed), 'certificate')}
          >
            {busy === 'get' ? <Spinner data-icon="inline-start" /> : <ShieldCheckIcon data-icon="inline-start" />}
            Get certificate
          </Button>
        )
      case 'cancel':
        return (
          <Button size="sm" variant="outline" disabled={busy !== null} onClick={() => void run('cancel', actions.cancel, 'certificate')}>
            {busy === 'cancel' && <Spinner data-icon="inline-start" />}
            Cancel
          </Button>
        )
      case 'renew':
      case 'renew_quiet':
        return (
          <Button size="sm" variant={cert.action === 'renew' ? 'outline' : 'ghost'} disabled={locked} onClick={() => void run('renew', actions.renew, 'certificate')}>
            {busy === 'renew' ? <Spinner data-icon="inline-start" /> : <RefreshCwIcon data-icon="inline-start" />}
            Renew now
          </Button>
        )
      case null:
        return null
    }
  })()

  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle>Set-up steps</CardTitle>
        <CardDescription>What this PC can check. It cannot test from outside: Let’s Encrypt’s check proves the domain, router and firewall, and TradingView’s first alert proves the rest.</CardDescription>
        <CardAction>{aside}</CardAction>
      </CardHeader>
      {refusal?.at === 'address' && <RefusalAlert refusal={refusal.refusal} className="mx-4 w-auto" />}
      <form id={formId} onSubmit={(e) => void save(e)} noValidate>
        <ol aria-label="Set-up steps">
          <Step tone={typingDomain ? 'off' : dns.tone} name="Alert domain" action={changeButton('domain', 'alert domain')}>
            {typingDomain ? (
              <>
                <Input
                  aria-label="Alert domain"
                  className="max-w-80"
                  placeholder="Such as alerts.yourdomain.example"
                  autoComplete="off"
                  spellCheck={false}
                  value={domain}
                  aria-invalid={!!errors.domain}
                  onChange={(e) => setDomain(e.target.value)}
                />
                {errors.domain ? (
                  <span className="text-destructive" role="alert">
                    {errors.domain}
                  </span>
                ) : (
                  <Sub>A name under your own domain with an A record to your static IPv4 address (not shared with others by your provider). TradingView does not send to IPv6.</Sub>
                )}
              </>
            ) : (
              <>
                <Mono>{s.domain}</Mono>
                <Sub>{dns.sub}</Sub>
              </>
            )}
          </Step>
          <Step tone={typingPort ? 'off' : portWords.tone} name="Port on this PC" action={changeButton('port', 'port on this PC')}>
            {typingPort ? (
              <>
                <Input
                  aria-label="Port on this PC"
                  className="w-30 font-mono"
                  inputMode="numeric"
                  autoComplete="off"
                  value={port}
                  aria-invalid={!!errors.port}
                  onChange={(e) => setPort(e.target.value)}
                />
                {errors.port ? (
                  <span className="text-destructive" role="alert">
                    {errors.port}
                  </span>
                ) : (
                  <Sub>Any free port from 1024 to 65535; the router forwards public port 443 to it.</Sub>
                )}
              </>
            ) : (
              <>
                <span>
                  <Mono>{s.port}</Mono> · {portWords.main}
                </span>
                <Sub>{portWords.sub}</Sub>
              </>
            )}
          </Step>
          <Step tone={router.tone} name="Router">
            <span>
              Forward public TCP <Mono>443</Mono> to this PC, <Mono>{routerTarget(view.lan_address, shownPort)}</Mono>
            </span>
            <Sub>{router.sub}</Sub>
          </Step>
          <Step tone={firewall.tone} name="Firewall">
            <span>
              Allow inbound TCP <Mono>{shownPort}</Mono> on this PC
            </span>
            <Sub>{firewall.sub}</Sub>
          </Step>
          <Step tone={cert.tone} name="Certificate" action={certButton}>
            {cert.main && <span className="wrap-anywhere">{cert.main}</span>}
            {cert.agreement && cert.action === 'get' && (
              <label className="my-0.5 flex items-start gap-2 select-none">
                <Checkbox checked={agreed} disabled={locked} onChange={setAgreed} />
                <span>
                  I agree to{' '}
                  <Button variant="link" size="xs" className="h-auto px-0 text-xs/relaxed" onClick={actions.openTerms}>
                    Let’s Encrypt’s Subscriber Agreement
                    <ExternalLinkIcon data-icon="inline-end" />
                  </Button>
                </span>
              </label>
            )}
            {cert.sub && <Sub>{cert.sub}</Sub>}
            {limit && cert.action === 'get' && <span className="text-warning">{limit}</span>}
            {refusal?.at === 'certificate' && <RefusalAlert refusal={refusal.refusal} className="mt-1" />}
          </Step>
          <Step tone={tv.tone} name="TradingView">
            <span>In each TradingView alert: Webhook URL = the alert address above</span>
            <Sub>{tv.sub}</Sub>
          </Step>
        </ol>
      </form>
    </Card>
  )
}

export function CertificateCard({ view, today }: { view: AlertAddressView; today: string }) {
  const s = view.status
  const c = s.certificate
  if (!c) return null
  const valid = validWords(c)
  const renewal = renewalLine(s, today)
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Certificate</CardTitle>
      </CardHeader>
      <KeyValues
        rows={[
          { name: 'Issued by', value: c.issuer },
          { name: 'For', value: <Mono>{c.domain}</Mono> },
          {
            name: 'Valid',
            value: (
              <>
                <span>{valid.main}</span>
                <Sub>{valid.sub}</Sub>
              </>
            ),
          },
          {
            name: 'Renewal',
            value: (
              <>
                {renewal.failing ? <StatusBadge tone="warning">{renewal.main}</StatusBadge> : <span>{renewal.main}</span>}
                {renewal.sub && <Sub>{renewal.sub}</Sub>}
              </>
            ),
          },
          {
            name: 'Private key',
            value: (
              // One block, so a long line wraps beside the lock instead of dropping under it.
              <span className="flex min-w-0 items-start gap-1.5">
                <LockIcon aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                <span>{privateKeyWords(view)}</span>
              </span>
            ),
          },
          { name: 'Let’s Encrypt account', value: <span>{accountWords(view.agreed)}</span> },
        ]}
      />
    </Card>
  )
}

/** A sender's last message: the time today, else the day and time. */
const lastWords = (at: string | null, today: string) => (at === null ? '' : istDay(at) === today ? fmtTime(at) : shortDateMinute(at))

export function SendersCard({ view, today, stale, onEdit }: { view: AlertAddressView; today: string; stale: boolean; onEdit: () => void }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>Allowed senders</CardTitle>
        <CardDescription>Only these may send to the alert address; any other is dropped before its request is read.</CardDescription>
        <CardAction>
          <Button size="sm" variant="outline" disabled={stale} onClick={onEdit}>
            <PencilIcon data-icon="inline-start" />
            Edit list
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="px-0">
        <Table aria-label="Allowed senders">
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead className="pl-4 text-muted-foreground">Address</TableHead>
              <TableHead className="text-muted-foreground">Who</TableHead>
              <TableHead className="pr-4 text-muted-foreground">Last message</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {view.senders.map((sender) => (
              <TableRow key={sender.address}>
                <TableCell className="pl-4 font-mono">{sender.address}</TableCell>
                <TableCell>{sender.tradingview ? 'TradingView' : 'Added by you'}</TableCell>
                <TableCell className="pr-4 font-mono text-muted-foreground">{lastWords(sender.last_message, today)}</TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
        <InfoNote className="px-4 pt-3 pb-1">{sendersNote(view)}</InfoNote>
      </CardContent>
    </Card>
  )
}

/** The checks in order (rules C1-C9, F9), as the message format document says them. */
const CHECKS = [
  'From an allowed sender, over HTTPS, at most 4 KB, answered within 2 seconds.',
  'A JSON message with every field: strategy, instrument, side, previous side, side since and its price, candle time, script version, secret code.',
  'A known, active strategy with its right secret code, and a side that strategy sends. A wrong code, a retired strategy and an unknown one get the same answer.',
  'An instrument with an alert on that strategy.',
  'A candle on the strategy’s candles that has finished (from 20 s before its end) and is not late (up to one candle length after its end).',
  'Not a candle already received, and not older than the newest one.',
]

export function ChecksCard() {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle>What {brand.product} checks on every message</CardTitle>
        <CardDescription>In this order; the first check that fails decides, and the message is recorded with the reason.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <ol className="flex list-decimal flex-col gap-1.5 pl-4.5 marker:text-muted-foreground">
          {CHECKS.map((check) => (
            <li key={check}>{check}</li>
          ))}
        </ol>
        <p className="text-muted-foreground">Accepted messages go to every run of that strategy on that instrument that is not stopped; each run decides on its own. With no such run, a message ends in “No action: no strategy runs”.</p>
      </CardContent>
    </Card>
  )
}

/** A strategy's secret code in the table: dots and Copy, or why there is none to copy. */
function SecretCell({ strategy, onCopy }: { strategy: StrategyView; onCopy: () => void }) {
  switch (strategy.secret.state) {
    case 'kept':
      return (
        <span className="flex items-center gap-1.5">
          <span className="font-mono">{DOTS}</span>
          <Button size="sm" variant="ghost" aria-label={`Copy ${strategy.name}’s secret code`} onClick={onCopy}>
            <CopyIcon data-icon="inline-start" />
            Copy
          </Button>
        </span>
      )
    case 'missing':
      return <span className="text-destructive">Not in this computer’s key store: make one on Strategies</span>
    case 'unreadable':
      return <span className="text-destructive">Cannot be read from the key store</span>
    case 'development':
      return <span className="text-muted-foreground">From the development settings</span>
  }
}

export function CodesCard({ strategies, error, onRetry, actions }: { strategies?: StrategiesView; error: unknown; onRetry: () => void; actions: SetupActions }) {
  // a retired strategy's messages are rejected, and DEMO is for this PC's development tools only
  const shown = strategies?.strategies.filter((s) => !s.retired_at && !s.development) ?? []
  const kept = strategies?.key_store === 'memory' ? 'kept in memory only (development setting)' : 'kept in this computer’s key store'
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle>Strategies and their secret codes</CardTitle>
        <CardDescription>Each strategy has its own code, {kept}. Add, change or retire strategies on Strategies.</CardDescription>
        <CardAction>
          <Button size="sm" variant="ghost" onClick={actions.openStrategies}>
            <ArrowRightIcon data-icon="inline-start" />
            Open Strategies
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="px-0">
        {!strategies && !error && (
          <div className="flex flex-col gap-1.5 px-4 pb-3" aria-busy="true" aria-label="Loading">
            <Skeleton className="h-6" />
            <Skeleton className="h-6" />
          </div>
        )}
        {!strategies && <ErrorState error={error} what="Could not read the strategies" onRetry={onRetry} className="mx-4 mb-3 w-auto" />}
        {strategies && shown.length === 0 && <p className="px-4 pb-3 text-muted-foreground">No strategies yet. Add one on Strategies; its secret code can be copied here then.</p>}
        {shown.length > 0 && (
          <Table aria-label="Strategies and their secret codes">
            <TableHeader>
              <TableRow className="hover:bg-transparent">
                <TableHead className="pl-4 text-muted-foreground">Strategy</TableHead>
                <TableHead className="text-muted-foreground">Candles</TableHead>
                <TableHead className="text-muted-foreground">Alerts</TableHead>
                <TableHead className="pr-4 text-muted-foreground">Secret code</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {shown.map((s) => (
                <TableRow key={s.strategy_id}>
                  <TableCell className="pl-4 font-medium">{s.name}</TableCell>
                  <TableCell className="font-mono">{s.candle_minutes} min</TableCell>
                  <TableCell className="whitespace-normal">{s.rows.length ? s.rows.map((r) => r.instrument).join(', ') : <Sub>none yet</Sub>}</TableCell>
                  <TableCell className="pr-4">
                    <SecretCell strategy={s} onCopy={() => actions.copySecret(s)} />
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}

export function SetupSkeleton() {
  return (
    <div className="flex flex-col gap-4" aria-busy="true" aria-label="Loading">
      <Skeleton className="h-28" />
      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]">
        <Skeleton className="h-96" />
        <Skeleton className="h-56" />
      </div>
    </div>
  )
}

export type SetupTabProps = {
  view: AlertAddressView
  strategies?: StrategiesView
  strategiesError: unknown
  onRetryStrategies: () => void
  today: string
  /** the view on screen is not current (the database is not reachable): nothing can be saved */
  stale: boolean
  actions: SetupActions
}

export function SetupTab({ view, strategies, strategiesError, onRetryStrategies, today, stale, actions }: SetupTabProps) {
  const when: MarketWhen = { today, marketOpen: view.market_open, nextOpen: view.next_open }
  return (
    <div className="flex flex-col gap-4">
      <AddressCard status={view.status} when={when} onCopy={(url) => actions.copy(url, 'Alert address')} />
      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]">
        <StepsCard view={view} when={when} stale={stale} actions={actions} />
        <div className="flex min-w-0 flex-col gap-4">
          <CertificateCard view={view} today={today} />
          <SendersCard view={view} today={today} stale={stale} onEdit={actions.editSenders} />
        </div>
      </div>
      <div className="grid items-start gap-4 lg:grid-cols-2">
        <ChecksCard />
        <CodesCard strategies={strategies} error={strategiesError} onRetry={onRetryStrategies} actions={actions} />
      </div>
    </div>
  )
}

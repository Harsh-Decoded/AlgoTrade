// The dialogs of a login under way and of its end (approved preview, states Login window, Dealer key and Login
// finished; rules A6, B2 and B7), the end of a "Log in" with the saved keys that did not work, and the Log out (part 6b
// preview, state Log out) and Unlink (rule A9) confirmations. The login window itself is the desktop's second window
// holding the broker's own page; this dialog only waits for it. A login with the key and secret has no window: the
// dialog waits for the broker's server (brief ALG-13 W4-W6, preview client-accounts v3, states Logging in and Pick the
// client).
import { useState, type ReactNode } from 'react'
import { AppWindowIcon, ArrowRightIcon, CheckIcon, CircleCheckIcon, CircleXIcon, GlobeIcon, InfoIcon, LockIcon, LogInIcon, LogOutIcon, TriangleAlertIcon, UnlinkIcon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { FieldLabel } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Spinner } from '@/components/ui/spinner'
import { KeyValues } from '@/components/app/data'
import { cancelledWords, keyKindWord, nextAppLoginWords, nextLoginWords, pageServer, pickClientWords, segmentsText, sessionDayWords, stageWords } from '@/components/app/accountWords'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import type { AccountView, AccountsStatus, LoginMethod, LoginOutcome, LoginView } from '@/lib/engine/types'

/** Dialogs that wait for the person elsewhere do not close on Escape or a click outside. */
const keepOpen = () => undefined

/** The login under way: with the key and secret, waiting for the broker's page, finishing, or a dealer key's client
 *  choice. Only the page's wait can be cancelled; the other stages end by themselves within seconds (rule W6). */
export function LoginDialog({
  login,
  onShowWindow,
  onCancel,
  onPick,
}: {
  login: LoginView
  onShowWindow: () => void
  onCancel: () => Promise<void>
  onPick: (clientCode: string) => Promise<void>
}) {
  const [busy, setBusy] = useState(false)
  const run = (action: () => Promise<void>) => {
    setBusy(true)
    void action().finally(() => setBusy(false))
  }
  if (login.stage.stage === 'pick_client') return <DealerDialog login={login} codes={login.stage.client_codes} busy={busy} onCancel={() => run(onCancel)} onPick={(code) => run(() => onPick(code))} />
  const waiting = login.stage.stage === 'waiting'
  return (
    <Dialog open onOpenChange={keepOpen} disablePointerDismissal>
      <DialogContent showCloseButton={false} aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>Log in to {login.account_name}</DialogTitle>
        </DialogHeader>
        <WaitBody login={login} />
        <DialogFooter>
          {waiting && (
            <Button variant="outline" onClick={onShowWindow}>
              <AppWindowIcon data-icon="inline-start" />
              Show login window
            </Button>
          )}
          <Button variant="outline" disabled={busy || !waiting} onClick={() => run(onCancel)}>
            Cancel login
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** `text` with `piece` in mono type, such as the server's address inside the sentence. */
function withMono(text: string, piece: string): ReactNode {
  const at = piece ? text.indexOf(piece) : -1
  if (at < 0) return text
  return (
    <>
      {text.slice(0, at)}
      <span className="font-mono">{piece}</span>
      {text.slice(at + piece.length)}
    </>
  )
}

/** What the waiting dialog says: the stage, and which server the login window's title should show (rule B7). */
export function WaitBody({ login }: { login: LoginView }) {
  const words = stageWords(login.stage, brand.product)
  return (
    <>
      <div role="status" className="flex flex-col items-center gap-2 py-3 text-center">
        <Spinner className="size-6" aria-hidden="true" />
        <b>{words.title}</b>
        <p className="text-muted-foreground">{login.stage.stage === 'logging_in' ? withMono(words.text, login.stage.server) : words.text}</p>
      </div>
      {login.stage.stage === 'waiting' && login.page_host && (
        <Alert>
          <GlobeIcon />
          <AlertDescription>
            <span>
              Check the address in the login window’s title: it should be your broker’s server, <span className="font-mono">{pageServer(login.page_host)}</span>. Closing that window
              cancels the login.
            </span>
          </AlertDescription>
        </Alert>
      )}
    </>
  )
}

function DealerDialog({ login, codes, busy, onCancel, onPick }: { login: LoginView; codes: string[]; busy: boolean; onCancel: () => void; onPick: (code: string) => void }) {
  const [picked, setPicked] = useState(codes[0] ?? '')
  const name = login.account_name
  return (
    <Dialog open onOpenChange={keepOpen} disablePointerDismissal>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Pick the client for {name}</DialogTitle>
          <DialogDescription>{pickClientWords(name)}</DialogDescription>
        </DialogHeader>
        <RadioGroup value={picked} onValueChange={(v) => setPicked(String(v))} aria-label="Client code" className="gap-1.5">
          {codes.map((code) => (
            <FieldLabel key={code} htmlFor={`client-${code}`} className="flex w-full items-center gap-2.5 rounded-md border px-3 py-2 font-mono font-normal has-data-checked:border-primary">
              <RadioGroupItem value={code} id={`client-${code}`} disabled={busy} />
              {code}
            </FieldLabel>
          ))}
        </RadioGroup>
        <Alert>
          <InfoIcon />
          <AlertDescription>One key, one account: the other clients on this key cannot be added as accounts yet. Cancel logs out and keeps nothing.</AlertDescription>
        </Alert>
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
          <Button disabled={busy || !picked} onClick={() => onPick(picked)}>
            {busy ? <Spinner data-icon="inline-start" /> : <CheckIcon data-icon="inline-start" />}
            Save account
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** The login worked (rule B2): what the account now has, and when the next login is due. */
export function DoneDialog({
  outcome,
  account,
  today,
  keyStore,
  onOpen,
  onDone,
}: {
  outcome: LoginOutcome
  account: AccountView | undefined
  today: string
  keyStore: AccountsStatus['key_store']['kind']
  /** "Open Interactive API", once that page is built */
  onOpen?: () => void
  onDone: () => void
}) {
  if (outcome.result.result !== 'logged_in') return null
  return (
    <Dialog open onOpenChange={(open) => !open && onDone()}>
      <DialogContent className="sm:max-w-xl" showCloseButton={false} aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <CircleCheckIcon className="size-5 text-success" aria-hidden="true" />
            {outcome.account_name} is logged in
          </DialogTitle>
        </DialogHeader>
        <DoneBody outcome={outcome} account={account} today={today} keyStore={keyStore} />
        <DialogFooter>
          {onOpen && (
            <Button variant="outline" onClick={onOpen}>
              Open Interactive API
              <ArrowRightIcon data-icon="inline-end" />
            </Button>
          )}
          <Button onClick={onDone}>Done</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** What a finished login gave the account (approved preview, state Login finished), and who makes the next one: the app
 *  (brief ALG-25) or you. */
export function DoneBody({ outcome, account, today, keyStore }: { outcome: LoginOutcome; account?: AccountView; today: string; keyStore: AccountsStatus['key_store']['kind'] }) {
  if (outcome.result.result !== 'logged_in') return null
  const r = outcome.result
  return (
        <KeyValues
          className="px-0"
          rows={[
            {
              name: 'Client code',
              value: (
                <>
                  <span className="font-mono">{r.client_code}</span> <span className="text-muted-foreground">({keyKindWord(r.key_kind).toLowerCase()} key)</span>
                </>
              ),
            },
            { name: 'Session', value: sessionDayWords(r.session_day, today) },
            { name: 'Segments', value: segmentsText(r.segments) },
            ...(r.cannot_trade.length
              ? [
                  {
                    name: 'Cannot trade',
                    value: (
                      <span className="flex items-center gap-1.5 text-warning">
                        <TriangleAlertIcon className="size-3.5" aria-hidden="true" />
                        {r.cannot_trade.join(' and ')}: not among the account’s segments
                      </span>
                    ),
                  },
                ]
              : []),
            {
              name: 'Key and secret',
              value: (
                <>
                  <LockIcon className="size-3.5" aria-hidden="true" />
                  {keyStore === 'memory' ? 'kept in memory only (development)' : 'saved in this computer’s key store'}
                </>
              ),
            },
            { name: 'Next login', value: account?.app_login ? nextAppLoginWords(account.app_login, today) : nextLoginWords(r.next_login_day) },
          ]}
        />
  )
}

/** A "Log in" with the saved keys that was refused or cancelled: nothing changed; try again or close. */
export function OutcomeDialog({ outcome, onTryAgain, onClose }: { outcome: LoginOutcome; onTryAgain: () => void; onClose: () => void }) {
  const r = outcome.result
  if (r.result === 'logged_in') return null
  const cancelled = r.result === 'cancelled'
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent showCloseButton={false} aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{cancelled ? 'Login cancelled' : 'Login failed'}</DialogTitle>
        </DialogHeader>
        {cancelled ? (
          <WarningAlert role="status">
            <TriangleAlertIcon />
            <AlertDescription>{cancelledWords(r.reason)}</AlertDescription>
          </WarningAlert>
        ) : (
          <DangerAlert role="alert">
            <CircleXIcon />
            <AlertDescription>
              <span>
                {r.detail}{' '}
                <span className="text-muted-foreground">
                  Trace id <span className="font-mono">{r.trace_id}</span>
                </span>
              </span>
            </AlertDescription>
          </DangerAlert>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Close
          </Button>
          <Button onClick={onTryAgain}>
            <LogInIcon data-icon="inline-start" />
            Log in again
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** Until when nothing can trade after a log out: the next login is the account's way to log in (brief ALG-13 W1), or the
 *  app's own (brief ALG-25 J7). */
function untilNextLogin(loginMethod: LoginMethod, byItself: boolean): string {
  if (byItself)
    return `the next login: yours, or ${brand.product}’s own when you open it again or at 08:25 IST on the next trading day. To stop trading for longer, stop its runs.`
  return `you log in again${loginMethod === 'key_and_secret' ? ' with its key and secret' : ', which needs your password and TOTP'}.`
}

/** What "Log out" says it does: end the session, or stop the app's tries to get one (brief ALG-25 J7). */
export function LogOutText({ name, loginMethod, byItself, trying }: { name: string; loginMethod: LoginMethod; byItself: boolean; trying: boolean }) {
  return (
    <>
      {trying ? `${brand.product} stops logging in now.` : `${brand.product} ends its API session with the broker now and removes it from this computer’s key store.`} Nothing can trade on {name} until{' '}
      {untilNextLogin(loginMethod, byItself)} Your login in the broker’s own trading terminal stays as it is.
    </>
  )
}

/** "Log out" asks first and names what stops (rule B4; Interactive API preview, state Log out). */
export function LogOutDialog({
  name,
  loginMethod,
  byItself,
  trying,
  onLogOut,
  onCancel,
}: {
  name: string
  loginMethod: LoginMethod
  /** the app logs the account in by itself (brief ALG-25) */
  byItself: boolean
  /** there is no session yet: the app is trying to log in */
  trying: boolean
  onLogOut: () => Promise<void>
  onCancel: () => void
}) {
  const [busy, setBusy] = useState(false)
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Log out of {name}?</DialogTitle>
          <DialogDescription>
            <LogOutText name={name} loginMethod={loginMethod} byItself={byItself} trying={trying} />
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={busy}
            onClick={() => {
              setBusy(true)
              void onLogOut().finally(() => setBusy(false))
            }}
          >
            {busy ? <Spinner data-icon="inline-start" /> : <LogOutIcon data-icon="inline-start" />}
            Log out
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** Unlink asks first (rule A9, PICK 4): what goes and what stays. */
export function UnlinkDialog({ name, onUnlink, onCancel }: { name: string; onUnlink: () => Promise<void>; onCancel: () => void }) {
  const [busy, setBusy] = useState(false)
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Unlink {name}?</DialogTitle>
          <DialogDescription>
            {brand.product} logs out of {name}’s API session at the broker and removes its key, secret and session from this computer’s key store. Nothing can trade on {name}{' '}
            afterwards.
          </DialogDescription>
        </DialogHeader>
        <p className="text-muted-foreground">{name} stays in this list as unlinked, with its history and records. “Link again” asks for the key and secret and a new login.</p>
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={busy}
            onClick={() => {
              setBusy(true)
              void onUnlink().finally(() => setBusy(false))
            }}
          >
            {busy ? <Spinner data-icon="inline-start" /> : <UnlinkIcon data-icon="inline-start" />}
            Unlink
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

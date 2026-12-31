// The Client accounts page's cards (approved preview, states Logged in, No account yet, Log in needed, Account menu):
// the banners of accounts that need their login, the accounts table with each row's button and menu, "How the daily
// login works" and the account history from the audit log.
import { ArrowRightIcon, CircleXIcon, EllipsisVerticalIcon, HistoryIcon, LinkIcon, LogInIcon, LogOutIcon, PencilIcon, TriangleAlertIcon, UnlinkIcon, UserPlusIcon, UsersIcon } from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { accountBanner, canLogOut, historyBadge, keyKindWord, loginBadge, providerWord, rowAction, sessionWords } from '@/components/app/accountWords'
import { StatusBadge } from '@/components/app/badges'
import { ServerAddressText } from '@/components/app/serverAddress'
import { ErrorState, LoadingRows } from '@/components/app/states'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import type { AccountView, AccountsStatus, HistoryRow } from '@/lib/engine/types'
import { fmtClock, fmtShortDate, fmtTime, istDay } from '@/lib/format'

export type RowActions = {
  logIn: (a: AccountView) => void
  logOut: (a: AccountView) => void
  edit: (a: AccountView) => void
  linkAgain: (a: AccountView) => void
  unlink: (a: AccountView) => void
  /** "Interactive API", once that page is built */
  open?: (a: AccountView) => void
  /** a login is under way: no second one starts (rule B7) */
  loginUnderWay: boolean
}

/** One banner per account that needs its login (rules B5 and B6). */
export function AccountBanners({ status, today, onLogIn, loginUnderWay }: { status: AccountsStatus; today: string; onLogIn: (a: AccountView) => void; loginUnderWay: boolean }) {
  return status.accounts.map((a) => {
    const banner = accountBanner(a, status.light, today)
    if (!banner) return null
    const Box = banner.tone === 'destructive' ? DangerAlert : WarningAlert
    const Icon = banner.tone === 'destructive' ? CircleXIcon : TriangleAlertIcon
    return (
      <Box key={a.account_id} role="status">
        <Icon />
        <AlertTitle>{banner.title}</AlertTitle>
        <AlertDescription>{banner.text}</AlertDescription>
        <AlertAction>
          <Button size="sm" disabled={loginUnderWay} onClick={() => onLogIn(a)}>
            <LogInIcon data-icon="inline-start" />
            Log in
          </Button>
        </AlertAction>
      </Box>
    )
  })
}

/** Before any account exists. */
export function NoAccountCard({ onAdd, disabled }: { onAdd: () => void; disabled: boolean }) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Accounts</CardTitle>
      </CardHeader>
      <Empty className="py-6">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <UsersIcon />
          </EmptyMedia>
          <EmptyTitle>No client account yet</EmptyTitle>
          <EmptyDescription>
            Each strategy run trades for one client account. Add one with its Interactive API key and secret from your broker.
          </EmptyDescription>
        </EmptyHeader>
        <EmptyContent>
          <Button disabled={disabled} onClick={onAdd}>
            <UserPlusIcon data-icon="inline-start" />
            Add account
          </Button>
        </EmptyContent>
      </Empty>
    </Card>
  )
}

function RowMenu({ account, actions }: { account: AccountView; actions: RowActions }) {
  const linked = account.state.state !== 'unlinked'
  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger render={<DropdownMenuTrigger render={<Button variant="ghost" size="icon-sm" aria-label={`More for ${account.name}: log in again, edit, log out, unlink`} />} />}>
          <EllipsisVerticalIcon />
        </TooltipTrigger>
        <TooltipContent>More: log in again, edit, log out, unlink</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end" className="w-48">
        {linked ? (
          <>
            <DropdownMenuGroup>
              <DropdownMenuItem disabled={actions.loginUnderWay || account.state.state === 'keys_unavailable'} onClick={() => actions.logIn(account)}>
                <LogInIcon />
                Log in again
              </DropdownMenuItem>
              <DropdownMenuItem onClick={() => actions.edit(account)}>
                <PencilIcon />
                Edit
              </DropdownMenuItem>
            </DropdownMenuGroup>
            <DropdownMenuSeparator />
            <DropdownMenuGroup>
              <DropdownMenuItem disabled={!canLogOut(account)} onClick={() => actions.logOut(account)}>
                <LogOutIcon />
                Log out
              </DropdownMenuItem>
              <DropdownMenuItem variant="destructive" onClick={() => actions.unlink(account)}>
                <UnlinkIcon />
                Unlink
              </DropdownMenuItem>
            </DropdownMenuGroup>
          </>
        ) : (
          <DropdownMenuGroup>
            <DropdownMenuItem disabled={actions.loginUnderWay} onClick={() => actions.linkAgain(account)}>
              <LinkIcon />
              Link again
            </DropdownMenuItem>
          </DropdownMenuGroup>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function FirstButton({ account, actions }: { account: AccountView; actions: RowActions }) {
  switch (rowAction(account)) {
    case 'open':
      return actions.open ? (
        <Button variant="ghost" size="sm" onClick={() => actions.open?.(account)}>
          Interactive API
          <ArrowRightIcon data-icon="inline-end" />
        </Button>
      ) : null
    case 'log_in':
      return (
        <Button size="sm" disabled={actions.loginUnderWay} onClick={() => actions.logIn(account)}>
          <LogInIcon data-icon="inline-start" />
          Log in
        </Button>
      )
    case 'edit':
      return (
        <Button size="sm" variant="outline" onClick={() => actions.edit(account)}>
          <PencilIcon data-icon="inline-start" />
          Edit
        </Button>
      )
    case 'link_again':
      return (
        <Button size="sm" variant="outline" disabled={actions.loginUnderWay} onClick={() => actions.linkAgain(account)}>
          <LinkIcon data-icon="inline-start" />
          Link again
        </Button>
      )
    case null:
      return null
  }
}

/** Under an account's name: what needs attention besides its login state (rules B6 and C7). */
function Notes({ account }: { account: AccountView }) {
  return (
    <>
      {account.cannot_trade.length > 0 && (
        <span className="flex items-center gap-1 text-warning">
          <TriangleAlertIcon className="size-3" aria-hidden="true" />
          Cannot trade {account.cannot_trade.join(' and ')}
        </span>
      )}
      {account.check_failed && (
        <span className="flex items-center gap-1 text-warning" title={account.check_failed.reason}>
          <TriangleAlertIcon className="size-3" aria-hidden="true" />
          Last check failed at {fmtTime(account.check_failed.at)}
        </span>
      )}
    </>
  )
}

/** What the account's live orders carry for the broker's algo ID (brief ALG-9 D1, PICK 109), or that it is not set. */
function AlgoCell({ account }: { account: AccountView }) {
  const algo = account.algo
  if (algo.choice === 'set') return <span className="font-mono">{algo.category ? `${algo.id} · ${algo.category}` : algo.id}</span>
  if (algo.choice === 'not_needed') return <span className="text-muted-foreground">Not needed</span>
  if (account.state.state === 'unlinked') return <span className="text-muted-foreground">—</span>
  return <StatusBadge tone="warning">Not set</StatusBadge>
}

export function AccountsCard({ status, today, actions }: { status: AccountsStatus; today: string; actions: RowActions }) {
  const where = status.key_store.kind === 'memory' ? 'only in memory (development setting)' : 'only in this computer’s key store'
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Accounts</CardTitle>
        <CardDescription>
          Every account, whichever one the header picks. Name, provider, server, client code and the live trading details are kept in the database; the key and secret {where}.
        </CardDescription>
      </CardHeader>
      <CardContent className="px-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="pl-4">Account</TableHead>
              <TableHead>Provider</TableHead>
              <TableHead>Client code</TableHead>
              <TableHead>Key</TableHead>
              <TableHead>Login</TableHead>
              <TableHead>Session</TableHead>
              <TableHead>Algo ID · category</TableHead>
              <TableHead>Server</TableHead>
              <TableHead className="pr-4 text-right">
                <span className="sr-only">Actions</span>
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {status.accounts.map((a) => {
              const badge = loginBadge(a, today, status.light.level === 'error')
              const unlinked = a.state.state === 'unlinked'
              return (
                <TableRow key={a.account_id} className={unlinked ? 'text-muted-foreground' : undefined}>
                  <TableCell className="pl-4 align-top font-medium">
                    <div className="flex flex-col gap-0.5">
                      {a.name}
                      <span className="text-xs font-normal">
                        <Notes account={a} />
                      </span>
                    </div>
                  </TableCell>
                  <TableCell className="align-top">{providerWord(a.provider)}</TableCell>
                  <TableCell className="align-top font-mono">{a.client_code}</TableCell>
                  <TableCell className="align-top">{keyKindWord(a.key_kind)}</TableCell>
                  <TableCell className="align-top">
                    <span className="flex flex-wrap items-center gap-1.5">
                      <StatusBadge tone={badge.tone}>{badge.word}</StatusBadge>
                      {badge.note && <span className="text-muted-foreground">{badge.note}</span>}
                    </span>
                  </TableCell>
                  <TableCell className="max-w-64 align-top whitespace-normal">
                    <span className={a.state.state === 'logged_in' ? undefined : 'text-muted-foreground'}>{sessionWords(a, today)}</span>
                  </TableCell>
                  <TableCell className="align-top">
                    <AlgoCell account={a} />
                  </TableCell>
                  <TableCell className="align-top text-muted-foreground">
                    <span className="flex flex-wrap items-center gap-1.5">
                      <ServerAddressText address={a.server} />
                    </span>
                  </TableCell>
                  <TableCell className="pr-4 text-right align-top">
                    <span className="inline-flex items-center gap-1">
                      <FirstButton account={a} actions={actions} />
                      <RowMenu account={a} actions={actions} />
                    </span>
                  </TableCell>
                </TableRow>
              )
            })}
          </TableBody>
        </Table>
      </CardContent>
    </Card>
  )
}

export function HowCard() {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">How the daily login works</CardTitle>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <ol className="flex list-decimal flex-col gap-1.5 pl-4">
          <li>“Log in” asks your broker for the day’s API session. With “Key and secret”, {brand.product} sends the saved key and secret: no login page, nothing to type.</li>
          <li>
            With “Broker’s login page”, “Log in” opens your broker’s login page in {brand.product}’s login window. Its title shows the page’s address. You type your user ID,
            password and TOTP there. {brand.product} reads nothing you type.
          </li>
          <li>On the page, the broker returns an access token. {brand.product} takes it, closes the window and finishes the login.</li>
          <li>
            The broker ends every API session before the next trading day. With “Key and secret”, {brand.product} logs in by itself: at 08:25 IST on trading days, when you open it
            later in the day, and again when the broker ends the session; “Log in by itself” in Edit turns that off. With “Broker’s login page”, you log in each trading morning
            before 09:15 IST. A restart during the day needs no new login.
          </li>
        </ol>
        <p className="text-xs text-muted-foreground">The key and secret stay in this computer’s key store. Your password and TOTP are never kept.</p>
      </CardContent>
    </Card>
  )
}

/** "Mon 14 Dec 16:20:03" in a table headed with IST. */
const dayClock = (at: string) => `${fmtShortDate(istDay(at))} ${fmtTime(at)}`

export function HistoryCard({ rows, error, onRetry }: { rows?: HistoryRow[]; error: unknown; onRetry: () => void }) {
  const empty = rows && rows.length === 0
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Account history</CardTitle>
        <CardDescription>From the audit log, newest first (times IST).{rows?.length ? ' Never the key, secret or session values.' : ''}</CardDescription>
      </CardHeader>
      <CardContent className="px-0">
        {!rows && !error && <LoadingRows rows={4} />}
        {!rows && <ErrorState error={error} what="Could not read the account history" onRetry={onRetry} className="mx-4 w-auto" />}
        {empty && (
          <Empty className="py-4">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <HistoryIcon />
              </EmptyMedia>
              <EmptyTitle>Nothing yet</EmptyTitle>
              <EmptyDescription>Accounts added, changed and unlinked, keys saved and removed, logins and logouts show here.</EmptyDescription>
            </EmptyHeader>
          </Empty>
        )}
        {rows && rows.length > 0 && (
          <Table aria-label="Account history">
            <TableBody>
              {rows.map((r) => {
                const badge = historyBadge(r.event)
                return (
                  <TableRow key={r.audit_id}>
                    <TableCell className="w-38 pl-4 font-mono" title={fmtClock(r.at)}>
                      {dayClock(r.at)}
                    </TableCell>
                    <TableCell className="w-24">{r.account_name}</TableCell>
                    <TableCell className="w-44">
                      <StatusBadge tone={badge.tone}>{badge.word}</StatusBadge>
                    </TableCell>
                    <TableCell className="pr-4 whitespace-normal text-muted-foreground">{r.detail}</TableCell>
                  </TableRow>
                )
              })}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}

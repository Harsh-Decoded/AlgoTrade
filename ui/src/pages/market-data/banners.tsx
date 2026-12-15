// The Market Data page's banners (approved preview: Reconnecting, Key used elsewhere, No list by 09:15; plus the
// stored keys refused at a timed login, which the alert of rule K4 points to). Each says what happened, what the app
// does about it, and the one action that helps. Stale prices, prices not moving and a slow PC clock show on the Data
// light, in the price cards and as alerts (brief ALG-5 part 5c), not as banners.
import type { ReactNode } from 'react'
import { CircleXIcon, DownloadIcon, KeyRoundIcon, PlugZapIcon, RefreshCwIcon, TriangleAlertIcon } from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { brand } from '@/lib/brand'
import type { MarketDataStatus } from '@/lib/engine/types'
import { fmtTime } from '@/lib/format'

export type BannerActions = {
  onReconnect: () => void
  onRetryNow: () => void
  onChangeKeys: () => void
  busy: boolean
}

function Action({ label, icon, onClick, primary, busy }: { label: string; icon: ReactNode; onClick: () => void; primary?: boolean; busy: boolean }) {
  return (
    <Button size="sm" variant={primary ? 'default' : 'outline'} disabled={busy} onClick={onClick}>
      {icon}
      {label}
    </Button>
  )
}

/** When a stream down in market hours turns Data red (rule H1), or that it has: " Data turns red at 10:03:11 if …". */
function redWords(md: MarketDataStatus): string {
  if (md.light.code === 'down_too_long') return ' Data is red: nothing new opens until it is back.'
  return md.down_turns_red_at ? ` Data turns red at ${fmtTime(md.down_turns_red_at)} if the stream is still down.` : ''
}

/** The banners for the state now; usually none. */
export function Banners({ md, actions }: { md: MarketDataStatus; actions: BannerActions }) {
  const c = md.connection
  const banners: ReactNode[] = []
  if (c.state === 'key_in_use_elsewhere')
    banners.push(
      <DangerAlert key="kicked" className="w-auto">
        <CircleXIcon />
        <AlertTitle>Stopped logging in at {fmtTime(c.since)} IST: another program is using this Market Data key.</AlertTitle>
        <AlertDescription>
          Another login ended our session 3 times in 10 minutes. Only one session is allowed per key, so close the other program (or the other copy of{' '}
          {brand.product}), then press Reconnect. Prices are stale; nothing new opens.
        </AlertDescription>
        <AlertAction>
          <Action label="Reconnect" icon={<RefreshCwIcon data-icon="inline-start" />} onClick={actions.onReconnect} primary busy={actions.busy} />
        </AlertAction>
      </DangerAlert>,
    )
  if (c.state === 'login_refused' && md.keys_stored)
    banners.push(
      <DangerAlert key="refused" className="w-auto">
        <CircleXIcon />
        <AlertTitle>Login refused at {fmtTime(c.at)} IST. The server said: “{c.reason}”.</AlertTitle>
        <AlertDescription>
          Prices stop until the next login at 08:25 IST on a trading day, or until you press Connect. If your broker gave you a new key or secret, enter it
          with Change keys. Trace id <span className="font-mono">{c.trace_id}</span>
        </AlertDescription>
        <AlertAction className="flex gap-1.5">
          <Action label="Change keys" icon={<KeyRoundIcon data-icon="inline-start" />} onClick={actions.onChangeKeys} busy={actions.busy} />
          <Action label="Connect" icon={<PlugZapIcon data-icon="inline-start" />} onClick={actions.onReconnect} primary busy={actions.busy} />
        </AlertAction>
      </DangerAlert>,
    )
  if (c.state === 'retrying')
    banners.push(
      <WarningAlert key="retrying" className="w-auto">
        <TriangleAlertIcon />
        <AlertTitle>Could not log in: {c.reason}.</AlertTitle>
        <AlertDescription>Trying again at {fmtTime(c.next_try_at)} IST.</AlertDescription>
        <AlertAction>
          <Action label="Try now" icon={<RefreshCwIcon data-icon="inline-start" />} onClick={actions.onRetryNow} busy={actions.busy} />
        </AlertAction>
      </WarningAlert>,
    )
  if (c.state === 'connected' && md.stream.state === 'reconnecting') {
    const s = md.stream
    banners.push(
      <WarningAlert key="reconnect" className="w-auto">
        <TriangleAlertIcon />
        <AlertTitle>
          Stream lost at {fmtTime(s.since)} IST: {s.reason}. Reconnecting.
        </AlertTitle>
        <AlertDescription>
          {s.tries === 0 ? 'No tries yet' : s.tries === 1 ? '1 try so far' : `${s.tries} tries so far`}; the next at {fmtTime(s.next_try_at)}. Prices count as
          stale 60 s after their last update, and nothing new opens while they are stale.{redWords(md)}
        </AlertDescription>
        <AlertAction>
          <Action label="Try now" icon={<RefreshCwIcon data-icon="inline-start" />} onClick={actions.onRetryNow} busy={actions.busy} />
        </AlertAction>
      </WarningAlert>,
    )
  }
  // the Data light turns red at 09:15 without today's list (rule L8)
  if (c.state === 'connected' && md.light.level === 'error' && md.list.state !== 'in_use' && md.list.state !== 'not_needed') {
    const l = md.list
    const detail =
      l.state === 'failing'
        ? `${l.tries === 1 ? '1 try' : `${l.tries} tries`} since 08:30 IST. The last, at ${fmtTime(l.last_at)}, failed: ${l.detail}.${l.next_try_at ? ` Next try at ${fmtTime(l.next_try_at)}.` : ''}`
        : 'It is being downloaded now.'
    banners.push(
      <DangerAlert key="nolist" className="w-auto">
        <CircleXIcon />
        <AlertTitle>No instrument list for today. Nothing new opens until one passes its checks.</AlertTitle>
        <AlertDescription>{detail} Positions already held can still be squared off.</AlertDescription>
        {l.state === 'failing' && (
          <AlertAction>
            <Action label="Try now" icon={<DownloadIcon data-icon="inline-start" />} onClick={actions.onRetryNow} busy={actions.busy} />
          </AlertAction>
        )}
      </DangerAlert>,
    )
  }
  return banners.length ? <>{banners}</> : null
}

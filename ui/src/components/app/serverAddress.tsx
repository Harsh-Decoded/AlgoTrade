// A server address of Market Data or of a client account's Interactive API may be plain http:// (decision 0040, brief
// ALG-11 rules H1 and H4; approved preview docs/design/screens/http-server-addresses). It is plainly marked every time:
// under the field, with http:// typed, an amber line takes the place of its help text; wherever the address shows, a
// "Not encrypted" tag stands next to it. Saving does not ask a second time.
import { ShieldAlertIcon } from 'lucide-react'
import { AlertDescription } from '@/components/ui/alert'
import { cn } from '@/lib/utils'
import { StatusBadge } from './badges'
import { WarningAlert } from './surfaces'

/** Whether a typed or saved server address is plain http://, which the engine uses as typed (rule H1). */
export function isPlainHttp(address: string): boolean {
  return address.trim().toLowerCase().startsWith('http://')
}

/** What goes over the network unencrypted with a plain http:// server, for each API (rule H4); a client account that
 *  logs in with its key and secret has no login page (brief ALG-13 W5). */
export const TRAVELS = {
  marketData: 'the key, the secret, the session and every price',
  interactive: 'the key, the secret, the session, the broker’s login page (your user ID, password and TOTP) and every order',
  interactiveKeys: 'the key, the secret, the session and every order',
} as const

/** The amber line under a server field with http:// typed, in place of the field's help text (rule H4). */
export function PlainHttpWarning({ travels }: { travels: string }) {
  return (
    <WarningAlert role="status">
      <ShieldAlertIcon />
      <AlertDescription>
        <span>
          <b>Not encrypted:</b> {travels} go over the network as plain text, where anyone on the way can read or change them. Use https:// if your broker offers
          it.
        </span>
      </AlertDescription>
    </WarningAlert>
  )
}

/** The tag next to a plain http:// address (rule H4). */
export function NotEncryptedTag() {
  return (
    <StatusBadge tone="warning" title="This address starts with http://: nothing on this connection is encrypted">
      <ShieldAlertIcon aria-hidden="true" />
      Not encrypted
    </StatusBadge>
  )
}

/** A server address as typed (rule H6), followed by the tag when it is plain http://; for a row that lays out its
 *  items (a key-value row, or a table cell's flex box). */
export function ServerAddressText({ address, className }: { address: string; className?: string }) {
  return (
    <>
      <span className={cn('font-mono', className)}>{address}</span>
      {isPlainHttp(address) && <NotEncryptedTag />}
    </>
  )
}

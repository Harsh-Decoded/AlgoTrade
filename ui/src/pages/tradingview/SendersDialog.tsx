// Allowed senders (rule F5, approved preview docs/design/screens/tradingview-alerts): the IPv4 addresses that may send to
// the alert address, TradingView's four by default; change the list only when TradingView announces new ones. Saving
// writes the old and new lists to the audit log (rule F10). The engine checks the list again when it saves it.
import { useState, type FormEvent } from 'react'
import { CheckIcon, InfoIcon, PlusIcon, Trash2Icon } from 'lucide-react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Dialog, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { RefusalAlert, refusalOf, type Refusal } from '@/components/app/refusal'
import { TallDialogContent } from '@/components/app/surfaces'

/** Four numbers from 0 to 255 with dots between them: an IPv4 address as TradingView publishes them. */
const IPV4 = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/

export const isIpv4 = (text: string) => IPV4.test(text.trim())

/** Why the list cannot be saved as it is, or null: every address valid, none twice, at least one, at most `max`. */
export function senderListProblem(list: string[], max: number): string | null {
  const addresses = list.map((a) => a.trim()).filter(Boolean)
  if (addresses.length === 0) return 'Keep at least one address: with none, TradingView could not send.'
  const bad = addresses.find((a) => !isIpv4(a))
  if (bad) return `“${bad}” is not an IPv4 address, such as 52.89.214.238.`
  const twice = addresses.find((a, i) => addresses.indexOf(a) !== i)
  if (twice) return `${twice} is in the list twice.`
  if (addresses.length > max) return `At most ${max} addresses.`
  return null
}

export function SendersDialog({
  senders,
  tradingview,
  max,
  onSave,
  onCancel,
}: {
  /** the list in force */
  senders: string[]
  /** TradingView's published addresses (Reset to TradingView's four) */
  tradingview: string[]
  max: number
  onSave: (senders: string[]) => Promise<void>
  onCancel: () => void
}) {
  const [list, setList] = useState(senders)
  const [adding, setAdding] = useState('')
  const [addError, setAddError] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [refusal, setRefusal] = useState<Refusal | null>(null)
  const [busy, setBusy] = useState(false)

  const edit = (i: number, value: string) => setList(list.map((a, j) => (j === i ? value : a)))
  const remove = (i: number) => setList(list.filter((_, j) => j !== i))
  const add = () => {
    const address = adding.trim()
    if (!isIpv4(address)) return setAddError('Type an IPv4 address, such as 52.89.214.238.')
    if (list.some((a) => a.trim() === address)) return setAddError(`${address} is in the list already.`)
    if (list.length >= max) return setAddError(`At most ${max} addresses.`)
    setList([...list, address])
    setAdding('')
    setAddError(null)
  }
  const save = async (event: FormEvent) => {
    event.preventDefault()
    const found = senderListProblem(list, max)
    setProblem(found)
    if (found) return
    setBusy(true)
    setRefusal(null)
    try {
      await onSave(list.map((a) => a.trim()).filter(Boolean))
    } catch (error) {
      setRefusal(refusalOf(error))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <TallDialogContent className="sm:max-w-[520px]" showCloseButton={false}>
        <form className="flex flex-col gap-4" onSubmit={(e) => void save(e)} noValidate>
          <DialogHeader>
            <DialogTitle>Allowed senders</DialogTitle>
            <DialogDescription>
              Only these IPv4 addresses may send to the alert address. TradingView publishes the four it sends from; change the list only if TradingView announces new ones.
            </DialogDescription>
          </DialogHeader>
          <ul className="flex flex-col gap-1.5" aria-label="Addresses">
            {list.map((address, i) => (
              <li key={i} className="flex items-center gap-2">
                <Input
                  aria-label={`Address ${i + 1}`}
                  className="flex-1 font-mono"
                  autoComplete="off"
                  spellCheck={false}
                  value={address}
                  aria-invalid={!!problem && !isIpv4(address)}
                  onChange={(e) => edit(i, e.target.value)}
                />
                <span className="w-21 flex-none text-muted-foreground">{tradingview.includes(address.trim()) ? 'TradingView' : 'Added by you'}</span>
                <Button type="button" size="icon-sm" variant="ghost" aria-label={`Remove ${address || `address ${i + 1}`}`} onClick={() => remove(i)}>
                  <Trash2Icon />
                </Button>
              </li>
            ))}
            <li className="flex flex-col gap-1">
              <span className="flex items-center gap-2">
                <Input
                  aria-label="Add an IPv4 address"
                  placeholder="Add an IPv4 address"
                  className="flex-1 font-mono placeholder:font-sans"
                  autoComplete="off"
                  spellCheck={false}
                  value={adding}
                  aria-invalid={!!addError}
                  onChange={(e) => {
                    setAdding(e.target.value)
                    setAddError(null)
                  }}
                  onKeyDown={(e) => {
                    if (e.key !== 'Enter') return
                    e.preventDefault()
                    add()
                  }}
                />
                <Button type="button" size="sm" variant="outline" onClick={add}>
                  <PlusIcon data-icon="inline-start" />
                  Add
                </Button>
              </span>
              {addError && (
                <span className="text-destructive" role="alert">
                  {addError}
                </span>
              )}
            </li>
          </ul>
          {problem && (
            <span className="text-destructive" role="alert">
              {problem}
            </span>
          )}
          <Alert>
            <InfoIcon />
            <AlertDescription>Saving writes the old and new lists to the audit log.</AlertDescription>
          </Alert>
          {refusal && <RefusalAlert refusal={refusal} />}
          <DialogFooter className="items-center">
            <Button
              type="button"
              variant="link"
              className="mr-auto px-0"
              onClick={() => {
                setList(tradingview)
                setProblem(null)
              }}
            >
              Reset to TradingView’s four
            </Button>
            <Button type="button" variant="outline" disabled={busy} onClick={onCancel}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy}>
              {busy ? <Spinner data-icon="inline-start" /> : <CheckIcon data-icon="inline-start" />}
              Save
            </Button>
          </DialogFooter>
        </form>
      </TallDialogContent>
    </Dialog>
  )
}

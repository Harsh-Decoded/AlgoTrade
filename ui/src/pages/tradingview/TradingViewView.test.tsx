// The TradingView alerts page in the states of the approved preview (brief ALG-7 part 7b test plan): working, not set
// up, ready for the certificate, getting it, failed, renewal failing, the database down, loading and failed reads; the
// Received tab with rows, chips and search, empty and stale; one message in full; and the senders list's own checks.
// Drawn from plain values with React's own server renderer, so no browser is needed (the dialog and the sheet are seen in
// the screenshots). Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { brand } from '@/lib/brand'
import type { AlertAddressView, ReceivedPage } from '@/lib/engine/types'
import { addressStatus, addressView, certificateBrief, notSetView, readyView, receivedDetail, receivedPage, receivedRow, runLine, strategiesView, traded } from '@/test/rows'
import { DetailBody, type ReceivedCardProps } from './received'
import { senderListProblem } from './SendersDialog'
import type { SetupActions } from './setup'
import { TradingViewScreen, type TradingViewScreenProps } from './TradingViewPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const done = async () => undefined
const actions: SetupActions = {
  copy: nothing,
  save: done,
  checkAgain: done,
  getCertificate: done,
  renew: done,
  cancel: done,
  openTerms: nothing,
  editSenders: nothing,
  copySecret: nothing,
  openStrategies: nothing,
}

/** Today's messages of the preview, newest first: four ADC TF messages, a duplicate, a retired strategy, a late one. */
function todayPage(over: Partial<ReceivedPage> = {}): ReceivedPage {
  const rows = [
    receivedRow(),
    receivedRow({ received_at: '2026-12-15T05:53:01.122Z', from: '54.218.53.128', candle_time: '2026-12-15T05:52:00Z', candle_end: '2026-12-15T05:53:00Z', decision_id: 403 }),
    receivedRow({ received_at: '2026-12-15T05:50:01.950Z', outcome: 'ignored', reason: 'duplicate', candle_time: '2026-12-15T05:49:00Z', decision_id: 400, decision: null }),
    receivedRow({ received_at: '2026-12-15T05:45:00.877Z', from: '52.32.178.7', strategy: 'TREND 15', side: 'flat', outcome: 'rejected', reason: 'retired_strategy', decision_id: null, decision: null }),
    receivedRow({
      received_at: '2026-12-15T05:26:20.412Z',
      from: '34.212.75.30',
      strategy: 'EMA Band',
      instrument: 'BANKNIFTY',
      side: 'flat',
      outcome: 'ignored',
      reason: 'late',
      candle_time: '2026-12-15T05:05:00Z',
      candle_end: '2026-12-15T05:15:00Z',
      decision_id: null,
      decision: null,
    }),
  ]
  return receivedPage(rows, { counts: { all: 163, traded: 0, no_action: 152, ignored: 3, rejected: 8 }, first_at: '2026-12-15T03:46:01Z', ...over })
}

const receivedProps = (over: Partial<ReceivedCardProps> = {}): ReceivedCardProps => ({
  pages: [todayPage()],
  error: null,
  onRetry: nothing,
  moreError: null,
  filter: 'all',
  onFilter: nothing,
  search: '',
  onSearch: nothing,
  loadingMore: false,
  onMore: nothing,
  selected: null,
  onDetails: nothing,
  onChain: nothing,
  staleSince: null,
  density: 'normal',
  ...over,
})

function draw(over: Partial<TradingViewScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <TradingViewScreen
      tab="setup"
      onTab={nothing}
      view={addressView()}
      error={null}
      stale={null}
      onRetry={nothing}
      strategies={strategiesView()}
      strategiesError={null}
      onRetryStrategies={nothing}
      today="2026-12-15"
      actions={actions}
      received={receivedProps()}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

const getting = (): AlertAddressView =>
  readyView({
    status: addressStatus({ state: { state: 'getting' }, getting: { kind: 'first', since: '2026-12-14T10:41:02Z' }, certificate: null, last_message: null }),
  })

describe('TradingView alerts: Setup', () => {
  it('working: the address with Copy, the six steps done, the certificate, the senders, the checks and the codes', () => {
    const { html, text } = draw()
    expect(text).toContain('TradingView alerts The address TradingView sends alerts to, straight to this PC on your own domain, and every alert received with its result.')
    expect(text).toContain('Setup Received 163')
    expect(text).toContain(
      'Alert address Paste it into the Webhook URL of every TradingView alert. Each strategy’s secret code goes into its script’s settings (below and on Strategies). https://alerts.yourdomain.example/hooks/tradingview Copy Working Last message 11:24:01 IST (ADC TF, NIFTY), answered in 3 ms.',
    )
    expect(text).toContain('Alert domain alerts.yourdomain.example Points to 203.0.113.24 (DNS A record). It must be your static IPv4 address; TradingView does not send to IPv6. Change')
    expect(text).toContain('Port on this PC 8443 · listening for HTTPS since 08:40:15 TradingView sends only to port 443')
    expect(text).toContain('Router Forward public TCP 443 to this PC, 192.168.1.20:8443 Proved by Let’s Encrypt’s check, Mon 14 Dec 16:12')
    expect(text).toContain('Firewall Allow inbound TCP 8443 on this PC Proved by Let’s Encrypt’s check, Mon 14 Dec 16:12')
    expect(text).toContain('Certificate Let’s Encrypt · valid until Sun 14 Mar 2027 16:12 IST Renews from Fri 12 Feb 2027, or earlier if Let’s Encrypt asks. Renew now')
    expect(text).toContain('TradingView In each TradingView alert: Webhook URL = the alert address above First message Tue 15 Dec 09:16:01 (ADC TF, NIFTY)')
    expect(text).toContain('Check again')
    expect(text).toContain(
      'Certificate Issued by Let’s Encrypt For alerts.yourdomain.example Valid Mon 14 Dec 2026 16:12 to Sun 14 Mar 2027 16:12 IST 90 days Renewal from Fri 12 Feb 2027 or earlier if Let’s Encrypt asks Private key in this computer’s key store Let’s Encrypt account made Mon 14 Dec 2026 16:11; Subscriber Agreement agreed then',
    )
    expect(text).toContain('Address Who Last message 52.89.214.238 TradingView 11:24:01 34.212.75.30 TradingView 11:20:01')
    expect(text).toContain('Dropped today from other addresses: 41, from 7 addresses (logged once an hour per address).')
    expect(text).toContain(`What ${brand.product} checks on every message In this order; the first check that fails decides`)
    expect(text).toContain('6. Not a candle already received, and not older than the newest one.'.slice(3))
    expect(text).toContain('Strategy Candles Alerts Secret code ADC TF 1 min NIFTY •••••••••••••••• Copy EMA Band 10 min NIFTY, BANKNIFTY •••••••••••••••• Copy')
    // a retired strategy cannot send; nothing here trades (rule G1) and no secret code is ever shown
    expect(text).not.toContain('TREND 15')
    expect(text).not.toMatch(/Place order|Square off now|Buy now|Sell now/)
    expect(html).toContain('data-tone="ok"')
  })

  it('not set up: the domain and port typed in place, Save, no certificate card, alerts only from this PC', () => {
    const { html, text } = draw({ view: notSetView(), today: '2026-12-14', received: receivedProps({ pages: [receivedPage([])] }) })
    expect(text).toContain('https://your-alert-domain/hooks/tradingview : no alert address yet Not set up')
    expect(text).toContain(`Until it is, alerts reach ${brand.product} only from this PC (127.0.0.1:8442, for development tools).`)
    expect(html).toContain('placeholder="Such as alerts.yourdomain.example"')
    expect(html).toMatch(/aria-label="Port on this PC"[^>]*value="8443"/)
    expect(text).toContain('Save')
    expect(text).not.toContain('Check again')
    expect(text).not.toContain('Change')
    expect(text).toContain('Router Forward public TCP 443 to this PC, 192.168.1.20:8443 On your internet router; Let’s Encrypt’s check proves it.')
    expect(text).toContain('Certificate From Let’s Encrypt, once the domain and port are saved.')
    expect(text).not.toContain('Issued by')
    expect(text).toContain('TradingView’s four published addresses.')
    expect(text).toContain('Setup Received 0')
  })

  it('f4 ready: Get certificate waits for the Subscriber Agreement; Change and Check again', () => {
    const { html, text } = draw({ view: readyView(), today: '2026-12-14' })
    expect(text).toContain('Waiting for the certificate Get the certificate in step 5; TradingView can send once it is in place.')
    expect(text).toContain('Port on this PC 8443 · listening since 16:10:30; until the certificate is in place it answers only Let’s Encrypt’s check')
    expect(text).toContain(`Certificate From Let’s Encrypt, free. ${brand.product} gets it and renews it through port 443. I agree to Let’s Encrypt’s Subscriber Agreement`)
    expect(text).toContain(`No email is needed: ${brand.product} itself alerts you about renewals. Get certificate`)
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*title="Agree to Let’s Encrypt’s Subscriber Agreement first"/)
    expect(text.match(/Change/g)).toHaveLength(2)
  })

  it('getting the certificate: the router and firewall being checked, Cancel', () => {
    const { html, text } = draw({ view: getting(), today: '2026-12-14' })
    expect(text).toContain('Getting the certificate TradingView can send once the certificate is in place.')
    expect(text).toContain('Router Forward public TCP 443 to this PC, 192.168.1.20:8443 Being checked by Let’s Encrypt now')
    expect(html).toContain('aria-label="Under way"')
    expect(text).toContain('Usually under a minute. Cancel')
  })

  it('certificate failed: Let’s Encrypt’s words, the checks used, and the limit once reached', () => {
    const failed = readyView({
      status: addressStatus({
        state: { state: 'not_working', problem: { kind: 'check_failed', text: 'Let’s Encrypt could not reach alerts.yourdomain.example: “Timeout during connect”', at: '2026-12-14T10:41:48Z' } },
        certificate: null,
        last_message: null,
      }),
      failed_checks: 5,
      checks_free_at: '2026-12-14T11:31:48Z',
      agreed: { at: '2026-12-14T10:41:01Z', terms_url: null },
    })
    const { html, text } = draw({ view: failed, today: '2026-12-14' })
    expect(text).toContain('Not working No certificate yet: Let’s Encrypt could not reach the address (step 5).')
    expect(text).toContain('Router Forward public TCP 443 to this PC, 192.168.1.20:8443 Not proved: check this rule on your router')
    expect(text).toContain('(5 used)')
    expect(text).toContain('Let’s Encrypt allows no more checks for this domain until 17:01:48 IST: 5 failed in the last hour.')
    expect(text).not.toContain('I agree to')
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>.*?Get certificate/)
  })

  it('f8 renewal failing: amber, the days left, the retries and Renew now', () => {
    const view = addressView({
      status: addressStatus({
        certificate: certificateBrief({ days_left: 9 }),
        renewal: { since: '2027-02-12T10:42:00Z', reason: 'could not reach Let’s Encrypt from this PC (connection timed out)', next_try: '2027-03-05T10:30:00Z', alerting: true },
        last_message: { at: '2027-03-05T04:32:01Z', strategy: 'ADC TF', instrument: 'NIFTY', handled_us: 3000 },
      }),
    })
    const { text } = draw({ view, today: '2027-03-05' })
    expect(text).toContain('Working · renewal failing Last message 10:02:01 IST (ADC TF, NIFTY). The certificate runs out on Sun 14 Mar 2027.')
    expect(text).toContain('Valid until Sun 14 Mar 2027 16:12 IST: 9 days left. Renewal failing since Fri 12 Feb')
    expect(text).toContain(`${brand.product} retries every 6 hours (next at 16:00) and alerts once a day.`)
    expect(text).toContain('Renewal Failing since Fri 12 Feb next try 16:00')
    expect(text).toContain('Renew now')
  })

  it('database not reachable: not updating since, dimmed, nothing can be saved', () => {
    const { html, text } = draw({ stale: { reason: 'the database is not reachable.', since: '2026-12-15T05:50:14Z' } })
    expect(text).toContain('Not updating since 11:20:14 IST: the database is not reachable. Try again')
    expect(html).toContain('class="opacity-60"')
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>.*?Edit list/)
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*aria-label="Change the alert domain"/)
  })

  it('loading and a failed read', () => {
    expect(draw({ view: undefined }).html).toContain('aria-busy="true"')
    const failed = draw({ view: undefined, error: new Error('engine not running') }).text
    expect(failed).toContain('Could not read the alert address engine not running Retry')
  })
})

describe('TradingView alerts: Received', () => {
  it('today’s messages, newest first, with the result, why and the decision; chips with the day’s counts', () => {
    const { html, text } = draw({ tab: 'received' })
    expect(text).toContain('Received Every message from TradingView, newest first, with its result. Today since 09:16; older days stay in the records.')
    expect(text).toContain('All 163 Traded 0 No action 152 Ignored 3 Rejected 8')
    expect(html).toMatch(/<button[^>]*aria-pressed="true"[^>]*>All/)
    expect(html).not.toContain('disabled=""')
    expect(text).toContain('Received (IST) From Strategy Instrument Side Candle Result Why Decision Details')
    expect(text).toContain('11:24:01.087 52.89.214.238 ADC TF NIFTY Long 11:23 No action no strategy runs D-404')
    expect(text).toContain('11:20:01.950 52.89.214.238 ADC TF NIFTY Long 11:19 Ignored same candle as D-400')
    expect(text).toContain('11:15:00.877 52.32.178.7 TREND 15 NIFTY Flat 11:23 Rejected retired strategy')
    expect(text).toContain('10:56:20.412 34.212.75.30 EMA Band BANKNIFTY Flat 10:35 Ignored late: 11 min 20 s after its candle ended')
    expect(text).toContain('Messages from senders that are not allowed do not show here; Allowed senders on the Setup tab counts them.')
    expect(text).not.toContain('Show more')
  })

  it('a message its runs traded on: Traded, with each run’s decision under it; a refused one names why (brief ALG-8 B8)', () => {
    const tradedRow = receivedRow({
      decision: traded([
        runLine({ held: 'flat', action: 'enter_long', reason: 'side_differs', outcome: 'placed' }),
        runLine({ run_id: 'r2', label: 'NIFTY ADC TF #2', held: 'long', action: 'no_action', reason: 'same_side' }),
      ]),
    })
    const shortRow = receivedRow({
      received_at: '2026-12-15T05:15:01.877Z',
      decision_id: 390,
      decision: traded([runLine({ held: 'flat', action: 'enter_long', reason: 'side_differs', outcome: 'margin_short', missing: '845433.25' })]),
    })
    const pages = [receivedPage([tradedRow, shortRow], { counts: { all: 2, traded: 1, no_action: 1, ignored: 0, rejected: 0 }, first_at: '2026-12-15T03:46:01Z' })]
    const { text } = draw({ tab: 'received', received: receivedProps({ pages }) })
    expect(text).toContain('All 2 Traded 1 No action 1 Ignored 0 Rejected 0')
    expect(text).toContain('11:24:01.087 52.89.214.238 ADC TF NIFTY Long 11:23 Traded NIFTY ADC TF #1: enter Long NIFTY ADC TF #2: holds Long, nothing to do D-404')
    expect(text).toContain('10:45:01.877 52.89.214.238 ADC TF NIFTY Long 11:23 Margin short NIFTY ADC TF #1: enter Long; paused, short by ₹8,45,433.25 D-390')
    const detail = textOf(renderToStaticMarkup(<DetailBody row={tradedRow} detail={receivedDetail()} error={null} onRetry={nothing} today="2026-12-15" onChain={nothing} />))
    expect(detail).toContain('Decision D-404 Traded NIFTY ADC TF #1: enter Long NIFTY ADC TF #2: holds Long, nothing to do')
  })

  it('more pages, the picked row, and a failed Show more', () => {
    const page = todayPage({ more: true })
    const { html, text } = draw({ tab: 'received', received: receivedProps({ pages: [page], selected: page.rows[0]!.receipt_id, moreError: new Error('timed out') }) })
    expect(text).toContain('Show more')
    expect(text).toContain('Could not read more alerts timed out Retry')
    expect(html).toContain('data-state="selected"')
  })

  it('never a message, none today, and none matching', () => {
    const never = draw({ tab: 'received', received: receivedProps({ pages: [receivedPage([])] }) }).text
    expect(never).toContain('No alerts received yet Make a TradingView alert with the alert address as its Webhook URL. Every message then shows here with its result, the reason and its decision.')
    const none = draw({ tab: 'received', received: receivedProps({ pages: [receivedPage([], { ever: true })] }) }).text
    expect(none).toContain('No messages today Messages come at each finished candle while the market is open; older days stay in the records.')
    const nomatch = draw({ tab: 'received', received: receivedProps({ pages: [receivedPage([], { ever: true })], search: 'SENSEX' }) }).text
    expect(nomatch).toContain('No messages match Try another result or search; the counts above are for the whole day.')
  })

  it('database not reachable: the rows as of then, dimmed', () => {
    const { html, text } = draw({ tab: 'received', received: receivedProps({ staleSince: '2026-12-15T05:50:14Z' }) })
    expect(text).toContain('Today as of 11:20:14 IST; older days stay in the records.')
    expect(html).toContain('[&amp;_tbody]:opacity-60')
  })

  it('one message in full: who, how fast, the side facts, the version, the checks and the body without the secret code', () => {
    const html = renderToStaticMarkup(<DetailBody row={receivedRow()} detail={receivedDetail()} error={null} onRetry={nothing} today="2026-12-15" onChain={nothing} />)
    const text = textOf(html)
    expect(text).toContain('From 52.89.214.238 TradingView Answered in 3 ms, HTTP 200 Side Long was Short; Long since 09:42 at 24,180.55 Candle 11:23 ended 11:24:00')
    expect(text).toContain('Script version 2026-12-14.1 the newest copy Decision D-404 No action: no strategy runs')
    expect(text).toContain('Checks passed From an allowed sender (TradingView) Every field present and valid')
    expect(text).toContain('Message as received, secret code removed { "candle_time": "2026-12-15T11:23:00+05:30", "instrument": "NIFTY",')
    expect(text).toContain('"secret": "[redacted]", "side": "Long"')
    const late = receivedRow({ outcome: 'ignored', reason: 'late', decision_id: null, decision: null })
    const lateText = textOf(
      renderToStaticMarkup(
        <DetailBody row={late} detail={receivedDetail({ ...late, message: null, checks: [{ passed: true, text: 'Every field present and valid' }, { passed: false, text: 'Late: came 11 min 20 s after its candle ended' }] })} error={null} onRetry={nothing} today="2026-12-15" onChain={nothing} />,
      ),
    )
    expect(lateText).toContain('Checks, up to the one that decided')
    // a message not followed has no alert row, so no script version line: the message itself shows it
    expect(lateText).not.toContain('Script version')
    expect(lateText).toContain(`Late: came 11 min 20 s after its candle ended ${brand.product} decides when a candle ends by this PC’s clock`)
  })
})

describe('the allowed senders’ own checks (rule F5)', () => {
  it('every address an IPv4 address, none twice, at least one, at most the limit', () => {
    expect(senderListProblem(['52.89.214.238', '34.212.75.30'], 16)).toBeNull()
    expect(senderListProblem(['', ' '], 16)).toBe('Keep at least one address: with none, TradingView could not send.')
    expect(senderListProblem(['52.89.214.300'], 16)).toBe('“52.89.214.300” is not an IPv4 address, such as 52.89.214.238.')
    expect(senderListProblem(['2001:db8::1'], 16)).toMatch(/is not an IPv4 address/)
    expect(senderListProblem(['52.89.214.238', ' 52.89.214.238 '], 16)).toBe('52.89.214.238 is in the list twice.')
    expect(senderListProblem(['1.1.1.1', '1.1.1.2', '1.1.1.3'], 2)).toBe('At most 2 addresses.')
  })
})

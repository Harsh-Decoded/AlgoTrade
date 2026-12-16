// The bell in the states of the approved preview (brief ALG-8c B2, PICK 62; docs/design/screens/logs-and-alerts, "The
// bell opened"): its count, red when one is urgent and amber for warnings only; its list with the unseen ones marked,
// their buttons and "All alerts"; no alerts yet. Drawn from plain values with React's own server renderer. Sample
// values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { Popover } from '@/components/ui/popover'
import { ALERTS, bellSummary, keptAlert } from '@/test/logs'
import { BellButton, BellList, bellLabel, type BellListProps } from './Bell'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const TODAY = '2026-12-15'

function drawList(over: Partial<BellListProps> = {}) {
  // The list's title belongs to its popover, as in the header.
  const html = renderToStaticMarkup(
    <Popover open>
      <BellList summary={bellSummary()} seenBefore={40} unseenBefore={1} today={TODAY} onClose={nothing} onLink={nothing} onAll={nothing} {...over} />
    </Popover>,
  )
  return { html, text: textOf(html) }
}

describe('the bell', () => {
  it('counts the alerts not seen: red when one is urgent, amber for warnings only, nothing when all are seen (rule B2)', () => {
    const urgent = renderToStaticMarkup(<BellButton summary={bellSummary()} open={false} />)
    expect(urgent).toContain('aria-label="Alerts: 1 not seen, one of them urgent"')
    expect(textOf(urgent).trim()).toBe('1')
    expect(urgent).toContain('bg-destructive')
    const warnings = renderToStaticMarkup(<BellButton summary={bellSummary({ unseen: 2, urgent: false })} open={false} />)
    expect(warnings).toContain('aria-label="Alerts: 2 not seen"')
    expect(warnings).not.toContain('bg-destructive')
    const seen = renderToStaticMarkup(<BellButton summary={bellSummary({ unseen: 0, urgent: false })} open={false} />)
    expect(seen).toContain('aria-label="Alerts"')
    expect(textOf(seen).trim()).toBe('')
    expect(bellLabel(undefined)).toBe('Alerts')
  })

  it('its list: the newest alerts with their buttons, the ones not seen marked, and All alerts (rules B2, B3)', () => {
    const { text } = drawList()
    expect(text).toContain('Alerts 1 not seen · the newest 3')
    expect(text).toContain(
      'Urgent, not seen: BANKNIFTY EMA Band #1 paused: margin short Enter Long needs ₹71,40,600.00; the paper ledger has ₹62,95,166.75. Add paper money or lower the lots, then Resume. 10:45:02 Open the run',
    )
    expect(text).toContain('Warning: Signals late: ADC TF on NIFTY')
    expect(text).not.toContain('Warning, not seen')
    expect(text).toContain('Warning: The 2027 holiday file is missing')
    expect(text).toContain('Mon 14 Dec 08:25:00 Instruments')
    expect(text).toContain('Opening this list marks them seen. All alerts')
  })

  it('a test alert is marked Test', () => {
    const test = keptAlert({ notice_id: 42, level: 'warning', title: 'Test alert', text: 'Alerts reach you here.', link: null, test: true })
    const { text } = drawList({ summary: bellSummary({ newest: [test, ...ALERTS], unseen: 1, urgent: false }), seenBefore: 41 })
    expect(text).toContain('Warning, not seen: Test alert Test Alerts reach you here.')
  })

  it('no alerts yet', () => {
    const { text } = drawList({ summary: bellSummary({ newest: [], unseen: 0, urgent: false }), seenBefore: null, unseenBefore: 0 })
    expect(text).toContain('Alerts No alerts yet. They show here as the app raises them.')
    expect(text).not.toContain('the newest')
  })
})

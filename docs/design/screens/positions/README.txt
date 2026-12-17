POSITIONS SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-16 by Smit (owner) | Task ALG-8 part 8b | Standard 17.0 | Decision 0032

FILE
2026-12-16_v1_preview.html: the clickable preview the owner approved, saved unchanged inside a
page wrapper that supplies the light-theme colours the chat gave it (only its title and the
wrapper comment differ from the copy attached in the chat). In the chat it was shown as a widget:
the same page with the styles, icons and helpers it does not use left out and its comment lines
dropped; both render the same. Open it in a browser. Fonts load from a public CDN and fall back
to system fonts offline. Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-8b_RECORDS.txt with its three previews (this one, Orders and Trades in
docs/design/screens/orders-and-trades, Trade history in docs/design/screens/trade-history) and
PICK 41-59, on 2026-12-16 at 02:53 UTC ("Approve all (8b)"). It belongs to part 8b.
States shown: Holding (two runs' legs and hedge, subtotals, the account's open P&L, the last minute
match); Reversing at the 09:15 open (a leg waiting for its fill with its fill check time, last
night's hedge "from trade 3, sold at 09:16"); P&L unknown (Market Data down, LTP as last seen with
its time); Needs attention (what the record and the paper ledger disagree on, in red, with Check
positions on Running strategies); Nothing open (Mon 7 Dec 2026); Loading; Database down. At 1366 x
768 and 1920 x 1080, dated Tue 15 Dec 2026, a NIFTY expiry day, client account CLIENT-04 on paper.
All data in it is fake (the runs and story of the approved 8a previews; made-up prices, times and
decision numbers; every P&L figure is worked out from the prices shown, in whole lots).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 8b (2026-12-16) built every state of this preview.
Compared at 1366 x 768 and 1920 x 1080 with a debug build of the app on a throwaway database,
the in-memory key store and the pretend XTS, the app's clock moved to Tue 15 Dec 2026 from 11:05
IST (an expiry day), client account CLIENT-04 on paper, the strategies' messages sent to the
app's own receiver (screenshots and preview-above-built pairs with the ALG-8b report). The
figures, times and decision numbers are the pretend XTS's and the screenshot run's; the runs
started that morning, so their legs are on 22 Dec (on an expiry day new trades take the next
expiry).
States reached the real way: Nothing open (before any run traded); Holding (three runs holding);
Reversing (NIFTY ADC TF #1 reversing to Short while the pretend XTS sent no ask, its new legs
waiting for their fills); P&L unknown (Market Data muted); Database down (the database stopped).
Not shot, and checked by tests instead: Needs attention (crates/engine/tests/runs_service.rs
b5_..., PositionsView.test.tsx "B5: ..."), last night's hedge after a change at the 09:15 open
(paper day f1_..., PositionsView "B3, B4: ..."), a leg expiring today with its roll note
(PositionsView "B6: ..."), outside market hours and Loading (PositionsView). They match the
preview, with these differences (K-41):
- Text a little larger than the preview's 13 px, so rows are a little taller (as K-31).
- The big figures in medium weight, as on Paper trading.
- P&L unknown: each LTP as last seen with its time, but no last known total (the app keeps no
  total from before the prices stopped).
- While a run reverses, its old legs stay listed as held until their closing orders fill, and
  its new legs show as waiting; the closing order itself is on Orders (Open).
- Nothing open names the runs holding nothing, without when their last trade ended.

VERSION 2: LIVE ROWS | Approved 2026-12-17 by Smit (owner) | Task ALG-9 part 9b | Decision 0039
FILE
2026-12-17_v2_live-rows_preview.html: the clickable preview the owner approved on 2026-12-17 at
13:54 UTC ("Approve all (http first, then 9b)") with the brief
.agent/briefs/ALG-9b_ALG-11_LIVE_RECORDS_AND_HTTP_ADDRESSES.txt (rules A to E, PICK 118 to 136),
saved unchanged as the full page; in the chat it was shown as a widget with its unused styles and
icons left out, and both render the same. Open it in a browser; fonts load from a public CDN and
fall back to system fonts offline. Throwaway mockup code: the app does not reuse it.
WHAT WAS APPROVED
Views: all modes (paper and live runs together, each with its badge, the "At the broker" column,
Open P&L per mode, two total rows, the broker's position not from AlgoTrade); live only; a live
leg open at the broker (waiting for its fill, then part-filled); differs from the broker (red line
with both figures, the banner, Check positions on Running strategies); no live run yet (the Mode
filter on Live).
Sample: Thu 17 Dec 2026, client account CLIENT-04, the stories of the 8b and 9a previews: NIFTY ADC
TF #1 and NIFTY EMA Band #1 on paper, NIFTY ADC TF #2 live with 1 lot from 09:58 (NIFTY lot 65,
tick 0.05). All data in it is fake, and every figure is checked by a script with the previews'
sources in the owner's project files (design/ALG-9b/src/story9b.py). The loading, empty and
database-down states stay as in version 1.
AS BUILT (2026-12-17, ALG-9 part 9b)
Part 9b built every view of this preview: paper and live runs together, each with its badge; the
Mode filter (All modes, Live only, Paper only; remembered); the "At the broker" column of a live
line; Open P&L and a total row per mode, never added; the broker's positions not from AlgoTrade; a
live leg waiting at the broker (open, then part-filled, in the broker's words); a run that differs
from the broker (the red line with both figures, the banner, the red "Last match"); Live with no
live run. Checked by tests (PositionsView.test.tsx "Positions with live runs (part 9b)",
recordWords.test.ts "Positions with live runs (9b B1-B5)", crates/engine/tests/live_records.rs);
no screenshots (the owner's word of 2026-12-16). Differences:
- A live leg waiting for its fill shows "—" for its LTP, as 8b's waiting lines (preview: the LTP).
- The card of positions not from AlgoTrade has no "Seen" column: a match keeps only what its last
  read found.
- The note under a line that differs: "The broker holds none: read twice, the second time at
  11:25:02." The time of the first read and the broker's order book are not kept by the match, so
  they are not named (Check positions shows the broker's side).
- A line newer than the last match: "next match 10:00:00" (preview "10:00"). A run waiting for its
  fills keeps 8b's line under its name, ending at its decision number (no "· trade 1").
- The tiles' small lines name no leg ("a leg waiting at the broker counts nothing yet"; preview
  "the put waiting counts nothing yet"), and Open lines counts lines waiting for a fill as 8b did.
  The broker lamp's line ends with the next match: "every minute in market hours; matches; the
  next at 11:25:00" ("the next when the market opens" outside market hours).
- A run holding legs without a hedge keeps 8b's words for it ("None now · bought at 15:15 (...)").
Added from the brief's edge cases, not drawn in the preview: when the last read of the broker
failed, or the next minute's match did not come, the broker's figures show dimmed, with why on
hover; in market hours the broker lamp then turns amber ("the next match did not come; the figures
at the broker are from then").

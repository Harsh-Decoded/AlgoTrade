STRATEGIES SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-15 by Smit (owner) | Task ALG-7 | Standard 17.0 | Decision 0029

FILE
2026-12-15_v1_preview.html: the clickable preview the owner approved, saved unchanged inside a
page wrapper that supplies the light-theme colours the chat gave it (only its title and the
wrapper comment differ from the copy shown). Open it in a browser. Fonts load from a public CDN
and fall back to system fonts offline. Throwaway mockup code: the app does not reuse it.
In the chat it was shown as two widgets (the chat refuses one this size): the screen states with
the row menu, and the eight dialogs. Both render the same as this file.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-7_STRATEGIES_ALERT_MAPPING.txt with its three previews (this one,
the Dashboard signal and the TradingView alerts screen in docs/design/screens/tradingview-alerts)
and PICK 1-26, on 2026-12-15 at 09:23 UTC ("Approve all (7a and 7b)"). This preview belongs to
part 7a.
States shown: Two strategies, A row late, Not mapped, Version differs, Just added, No
strategies, Loading, Database down, Retired, DEMO (development). Dialogs: Add strategy, Edit,
New code, Retire, Add alert, Remove alert, Add script copy, View script copy, Row menu. At
1366 x 768 and 1920 x 1080. "Just added" is dated Mon 14 Dec 2026 after the close, the rest Tue
15 Dec 2026 during market hours. All data in it is fake (strategies ADC TF, EMA Band, TREND 15
and DEMO; account CLIENT-04; made-up prices, times and decision numbers).
The header's TradingView light reads "This PC only" (grey) while no alert address is saved,
which is all of part 7a (brief H1).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 7a (2026-12-15) built every state and dialog of this preview. Compared at 1366 x 768 and
1920 x 1080 on a throwaway database with the in-memory key store and the pretend XTS, the app's
clock moved to the preview's days (Mon 14 Dec after the close, then Tue 15 Dec from 11:19 IST),
messages sent to the app's own receiver with the strategies' codes (screenshots and 36
preview-above-built pairs with the ALG-7a report; Loading is checked by a UI test). States
reached the real way: "A row late" by EMA Band's BANKNIFTY going quiet past its 11-minute alert
time, "Not mapped" by a message for an instrument without a row, "Version differs" by a message
naming 2026-12-15.1, "Database down" by stopping the database. They match the preview, with
these differences (known issue K-31):
- Text is a little larger than the preview's 13 px, as on every built screen, so a few lines
  wrap (a list entry's light and instruments, the notes in Settings AlgoTrade uses).
- Today's counts are since midnight IST ("counts since midnight"), not since 09:15: messages
  outside market hours count too.
- Step 3 of In TradingView says the alert address comes with the TradingView alerts screen
  (part 7b) and that until then only this PC can send messages, instead of showing an address.
  The row menu's "Copy alert address" is greyed until then.
- With the database down, the shell's banner (approved with the walking skeleton) and a "Not
  updating since ... Try again" line instead of a red banner inside the page; Add strategy and
  every change are greyed.
- The status bar does not list strategy changes ("ADC TF: alert added for NIFTY") and does not
  show a message with another script version in amber there; the row, Settings and the alert
  say it. A rejected alert is red there with its strategy and instrument, as in the preview.
- Add script copy has a remove (x) on each value row; Edit also shows the times' help and asks
  before a new candle length; "Where the rules run" has no tick on TradingView.
- Today's detail (on hover) lists each message not followed, newest first, instead of grouping
  them; the list's "Market closed" hint gives the first message's time.
- Instruments in Add alert say "Not in the latest instrument list" or "Not picked on
  Instruments" where it applies; DEMO's not-mapped instruments have no Add alert (DEMO is
  read-only).
- Times, prices and decision numbers are the pretend XTS's and the screenshot run's.
Fixed after the comparison: the sides are chips as in the preview; the long dialogs scroll
inside a small window instead of being cut at both ends; the picked instrument's tick is before
its name; toasts put their buttons under the words with an amber or red edge (all toasts of the
app); the status bar names a rejected alert's strategy and instrument in red, and keeps "PC" in
capitals in "PC clock behind".

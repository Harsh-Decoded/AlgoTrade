NEW STRATEGY RUN AND PAPER TRADING SCREENS: APPROVED PREVIEW
Version 1 | Approved 2026-12-15 by Smit (owner) | Task ALG-8 | Standard 17.0 | Decision 0031

FILE
2026-12-15_v1_preview.html: one clickable preview of two screens, New strategy run (Trading
group) and Paper trading (Testing group), as the owner approved it, saved unchanged inside a
page wrapper that supplies the light-theme colours the chat gave it (only its title and the
wrapper comment differ from the copy attached in the chat). In the chat it was shown as a widget:
the same page with the styles, icons and helpers it does not use left out and its comment lines
dropped; both render the same. Open it in a browser. Fonts load from a public CDN and fall back
to system fonts offline. Throwaway mockup code: the app does not reuse it.
docs/design/screens/paper-trading/README.txt points here for the Paper trading screen.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-8_STRATEGY_RUNS_PAPER_TRADING.txt with its four previews (this one,
Running strategies in docs/design/screens/running-strategies with its dialogs, the Dashboard in
docs/design/screens/dashboard) and PICK 1-40, on 2026-12-15 at 17:26 UTC ("Approve all (8a)").
It belongs to part 8a.
States shown: New strategy run: Ready to start, Field errors, Cannot start (no paper money),
Start: confirm (PICK 38). Paper trading: Paper ledger, No paper money yet, Set paper money, New
paper period (refused while anything is open), Loading, Database down. At 1366 x 768 and 1920 x
1080, dated Tue 15 Dec 2026, client account CLIENT-04 on paper. All data in it is fake (made-up
prices, margin figures, times and decision numbers; the ledger's figures are the Running
strategies preview's).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 8a (2026-12-15) built every state of New strategy run and Paper trading in this preview. Compared at 1366 x 768 and 1920 x 1080 with a debug build
of the app on a throwaway database, the in-memory key store and the pretend XTS, the app's clock
moved to Tue 15 Dec 2026 from 11:10 IST (an expiry day), client account CLIENT-04 on paper, the
strategies' messages sent to the app's own receiver (screenshots and 18 preview-above-built
pairs with the ALG-8a report). The figures, times and decision numbers are the pretend XTS's and
the screenshot run's; every message of that run carries the same "since" price (24,180.55), so
the Signal card shows it for each run.
States reached the real way: "Cannot start" and "No paper money yet" on an account before its
paper money was set; "Field errors" by typing wrong values; "New paper period" refused while two
positions were open; "Database down" by stopping the database. Loading (both screens) is checked
by UI tests (NewRunView.test.tsx, PaperView.test.tsx). They match the preview, with these
differences:
- Inputs are grey-filled, as every input of the app (the shared input style, K-33); the On/Off
  and Paper/Live controls take the column's width.
- Text is a little larger than the preview's 13 px (K-31), so a few lines wrap.
- "What this run will do" names both hedges ("PE about 3% below spot (Long) or CE about 3%
  above spot (Short)") while the strategy has sent no message today, and says "no message from
  ADC TF yet today: the run follows its first message".
- The header's TradingView light is grey (see the Running strategies README; K-32).

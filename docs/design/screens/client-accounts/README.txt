CLIENT ACCOUNTS SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-15 by Smit (owner) | Task ALG-6 | Standard 17.0 | Decision 0028

FILE
2026-12-15_v1_preview.html: the clickable in-chat preview the owner approved, saved
unchanged inside a page wrapper that supplies the light-theme colours the chat gave it.
Open it in a browser. Fonts load from a public CDN and fall back to system fonts offline.
Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-6_CLIENT_ACCOUNT_BROKER_LOGIN.txt with its two previews (this one
and docs/design/screens/interactive-api) and PICK 1-14, on 2026-12-15 at 04:27 UTC ("Approve
all"). This preview belongs to part 6a.
States shown: Logged in, No account yet, Add account, Login window, Dealer key, Login finished,
Login refused, Login cancelled, Log in needed, Header picker, Account menu, Edit, Unlink; at
1366 x 768 and 1920 x 1080. The first set-up states are dated Mon 14 Dec 2026 after the close,
the daily ones Tue 15 Dec 2026. All data in it is fake (accounts CLIENT-04 and CLIENT-07,
client codes DEMO412 and DEMO733, server https://xts.examplebroker.in).
The login window is drawn as its frame only: the broker's own page is theirs and is not drawn.

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 6a (2026-12-15) built every state of this preview. Compared at 1366 x 768 and 1920 x 1080
against the pretend XTS, with the app's clock moved from Mon 14 Dec 16:12 IST (set-up states) to
Tue 15 Dec 08:45 IST (the daily ones), and the pretend login page filled in the login window as
a person would (screenshots with the ALG-6a report): they match the preview, with these
differences (known issue K-26):
- The login window is a real window, 960 x 720, centred over the app, so it covers the waiting
  dialog; the preview drew its frame beside it. Its title reads "Log in to CLIENT-04 — <page
  address without the part after ?>".
- "Open Interactive API" (finished login) and the row's "Interactive API" appear since part 6b
  built that screen (2026-12-15); each opens it for that account. Log out asks first since 6b
  (the Interactive API preview's Log out question).
- Notes use the app's bordered note box, as on the Market Data screen; the preview's are grey.
- With several accounts needing a login, each has its own banner.
- "in AlgoTrade's login window" instead of "in an AlgoTrade login window": the product name is
  configurable (decision 0022), so the sentence needs no article.
Fixed to match the preview after the comparison: the account name's weight, full-width client
rows in the dealer pick with the picked one outlined, and the plain closing note of "How the
daily login works".

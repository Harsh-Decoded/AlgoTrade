# AlgoTrade

Desktop app that follows TradingView strategy signals and trades synthetic futures on
NSE/BSE F&O through the XTS broker API, with paper trading first.

Status: walking skeleton (ALG-3). The app starts, checks its settings, log folder, database
and alert receiver, receives TradingView-style alerts on 127.0.0.1, stores each one with its
decision and audit trail, and shows them live on the Dashboard. There are no strategy runs,
broker connections or orders yet, so every accepted alert ends in "No action".

Project rules and memory: `.agent/README.txt`. Decisions: `docs/decisions/`.

## Install once

| Tool | Version (tested) | Used for |
| --- | --- | --- |
| Rust, through rustup | the one in `rust-toolchain.toml` (1.100) | engine and desktop shell |
| Node.js with npm | 26 (`.nvmrc`) | UI |
| just | 1.59 | the commands below |
| PostgreSQL | 18, on PATH or in `PG_BIN` | dev database |
| Tauri system libraries | see [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) | the window: WebKitGTK 4.1 on Linux, WebView2 on Windows |
| cargo-deny, gitleaks | 0.22, 8.30 | `just check` |
| tauri-driver, WebKitWebDriver | 2.2 (`cargo install tauri-driver --locked`), see [WebDriver](https://v2.tauri.app/develop/tests/webdriver/) | `just e2e` only |

On Windows, set `PG_BIN` to the PostgreSQL 18 `bin` folder if it is not on PATH. The
end-to-end test on Windows needs Microsoft Edge Driver of the same version as Edge.

## Run

    just setup      # UI packages, .env with random dev secrets, .dev/settings.toml
    just db-up      # dev PostgreSQL 18 in .dev/postgres on 127.0.0.1:54329
    just run        # the desktop app; UI changes reload at once
    just send-alert # in a second terminal: a DEMO NIFTY Long alert for the last minute
    just fake-xts   # a pretend XTS (Market Data, client account login and book) on 127.0.0.1:18080
    just fake-acme  # a pretend certificate authority (made-up certificates) on 127.0.0.1:14000

`just send-alert --same` repeats the last alert (ignored as a duplicate), `--wrong-secret`
is rejected, `--side short|flat` changes the side, `--late` and `--early` send a late or an
unfinished candle. For a strategy added under Trading > Strategies (Ctrl+6),
`just send-alert --strategy "ADC TF" --secret` asks for its secret code (paste it after Copy);
every option is in `docs/alerts/ALERT_MESSAGE.txt`. `just db-down` stops the database.
`just fake-xts` prints the server address, key and secret to enter in the app under
Connections > Market Data, and the keys and made-up users for Connections > Client accounts:
"Log in" opens its pretend login page in the login window; Connections > Interactive API then
shows the account's margin and a made-up order book and positions (`just fake-xts --empty-book`
for none). On a computer without a key store,
set `key_store = "memory"` under `[market_data]`, `[accounts]`, `[strategies]` and
`[alert_address]` in `.dev/settings.toml` (the keys, codes, certificate keys and the day's
session are then forgotten when the app stops).

The alert receiver on this PC listens on 127.0.0.1:8442 (`just send-alert` sends there).
TradingView itself sends to the alert address on your own domain, set up under Connections >
TradingView alerts (Ctrl+7): the app gets its HTTPS certificate from Let's Encrypt. To try it
without a domain, run `just fake-acme`, set `acme_directory` under `[alert_address]` in
`.dev/settings.toml` to the address it prints, and use port 8443 on the Setup tab (its checks
come to that port); `--ca-file PATH` writes its certificate for `curl --cacert`.

`just xts-record` records a few minutes of your own XTS Market Data session on your PC (market
hours, app closed, the keys the app saved) into `.dev/recordings/`, with the key, secret and
session token removed; the file stays on your PC. See `docs/xts/XTS_MARKET_DATA_NOTES.txt`.

Development keeps everything in `.dev/` (settings, `logs/app.<IST date>.log`, the database
cluster) and the secrets in `.env`; git ignores both. Installed copies use the user data
folder named in `brand/brand.json` (Linux `~/.local/share/<folder>`, Windows
`%APPDATA%\<folder>`). Every setting is described in `config/settings.example.toml`.

## Test and check

    just test       # Rust unit, property and integration tests (needs just db-up), UI tests
    just e2e        # builds the app, starts it through tauri-driver: sends an alert and sees its
                    # row, sets up Market Data against the pretend XTS, opens Instruments,
                    # sees live prices on the Market Data screen and the header, runs Check now,
                    # adds a client account that logs in through the login window and
                    # shows its margin, order book and positions on Interactive API, adds a
                    # strategy with an alert and sees messages counted on its row, and sets
                    # up the alert address with a certificate from the pretend authority
    just check      # everything before a commit: format, lint, types, tests, build,
                    # licence and advisory checks, secret scan

There is no hosted CI (decision 0014): run `just check` before every commit.

## Layout

    crates/domain    pure trading rules (no I/O); docs/rules/trading-rules.txt lists them
    crates/engine    settings, logging, database, alert receiver and its message checks,
                     the alert address on your domain (HTTPS listener, Let's Encrypt
                     certificate), strategies and their alert rows, decisions, audit, Market
                     Data, daily instrument list, trading calendar (calendar/<year>.toml),
                     client accounts, the daily broker login and the broker's margin, order
                     book and positions (read-only)
    src-tauri        desktop shell: window, start-up checks, the broker's login window, commands
                     for the UI
    ui               Vite + React + shadcn (Base UI) screens, ported from PrimeRMS ui-new
    scripts/devtool  the Rust tool behind the just commands
    tests/scenarios  whole trading days replayed through the rules (scenario suite)
    tests/fake-xts   pretend XTS (Market Data, Interactive login and book; no order calls) for
                     development and tests
    tests/fake-acme  pretend certificate authority (ACME with the TLS-ALPN-01 check) for
                     development and tests
    brand            product name and logo: the only place the visible brand lives
    config           example settings
    docs             decisions, designs, the trading rule list, XTS notes (docs/xts) and the
                     alert message for the script author (docs/alerts)
    .agent           standard, project addendum, project memory, feature briefs

To rename the product, follow `brand/README.txt`.

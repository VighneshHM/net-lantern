# Real-network results

One row per real run of a case in [runbook.md](runbook.md). `Expected` and `Actual` are culprit names as the API writes them (`wifi_connection`, `adapter`, `router`, `modem_or_upstream`, `isp`, `internet_beyond`, `wider_internet`, `dns`, `sign_in_page`, `not_sure`) or `none` when no episode is expected or recorded. `Kind` is `outage` or `degradation`, as the episode was stored; it is informational and `lab-tally` does not score it. `Build` is the short git hash. Read the totals with `cargo run -p xtask -- lab-tally`.

| Date | Build | Network | Case | Expected | Actual | Kind | Notes |
|---|---|---|---|---|---|---|---|

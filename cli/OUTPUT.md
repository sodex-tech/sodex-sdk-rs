# CLI output for scripts and agents

Read machine output from stdout and keep stderr separate for diagnostics. Capture stdout even when the process exits with a nonzero status.

## Single responses

Use `--format json` for a single response. Branch on `ok` first, then inspect the result or error.

| Result | Exit status | JSON on stdout |
| --- | --- | --- |
| Successful command | Zero | `ok: true` and `data` |
| Batch with rejected or unresolved items | Nonzero | `ok: true` and ordered outcomes in `data.items` |
| Command error | Nonzero | `ok: false` and an `error` object |

Use `error.kind` in program logic and `error.message` for display. When available, `error.http_status` contains the numeric HTTP response status. An HTTP 429 can include `error.retry_after_seconds`. A ValueChain RPC rejection can include `error.rpc_code` and, for a contract revert, `error.revert_data`. Consumers should tolerate additional fields and unknown variants.

## Batch results

`data.status` summarizes the batch as `submitted`, `partial`, `rejected`, or `unknown`. Each item carries a `reference` and its own `status` (`accepted`, `rejected`, or `unknown`). Read each outcome before deciding which orders need attention. An accepted placement may still be open. A rejection of the whole request can arrive as a command error.

Perps batch cancellation pairs receipts with requests by position. If receipt counts differ or an echoed ID conflicts with its request, the items are marked `unknown`. Look up the original order references to determine their state.

## Uncertain submissions

A write that may have reached the service can return `error.kind` equal to `submission_unknown`. Use `error.reference`, when present, to look up the original request before submitting again. For a ValueChain broadcast the reference is the locally computed transaction hash. For API key registration or Builder approvals, check both markets with `sodex api-key registered` or `sodex public <ADDRESS> builders`.

## Streams

`spot stream` and `perps stream` emit JSON Lines. Parse each line independently and dispatch on `type`. Market or account payloads use `data`. Lifecycle events include `connected`, `disconnected`, `recovered`, and `gap`. A disconnect may be followed by recovery. A terminal stream error emits `{"type":"error","error":{…}}` and exits nonzero. The `--count` limit counts only data events.

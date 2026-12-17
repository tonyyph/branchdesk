# trace-correlation v1 (synthetic)

Hand-written runs for release gate B (docs/release-readiness.md). One
operation `checkout` with two parallel requests (`GET /cart`, `GET /profile`)
from `mobile.app`. All values are made up.

| run | what it holds |
|---|---|
| `base` | requests r1 /cart, r2 /profile; responses in request order; two renders |
| `reversed` | same content, the /profile response arrives before /cart |
| `reversed-bug` | reversed, and the /profile response says `tier: silver` (the bug) |
| `retry` | /cart sent twice (r1 times out with no response, r3 answers) |
| `noreq-base` / `noreq-reversed` | no `request_id` anywhere; responses reversed in the second |
| `reconnect` | as `base`, but the capture reconnected before the badge render: `seq` starts again at 1 on that event (`quality.gap`) |
| `offsets` | a backend source in `+07:00`, a response in `-05:00`; backend lines first in the file |

Expected results are in `expected/compare.json`, written by hand from the
table above, not produced by Branch Desk.

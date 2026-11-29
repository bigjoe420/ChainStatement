# demo-fixtures — generated artifacts, embedded in the binary

These JSON files are **generated artifacts**, committed so demo modes
(M3.3) render instantly with zero Helius credits and no API key. They
are embedded at compile time via `include_str!` in `src/demo.rs`.

| File | Source | Network cost to regenerate |
|------|--------|---------------------------|
| `devnet.json` | Shape corpus (`test-fixtures/decoded-shapes.json`, live-verified leaf field shapes) + owner-wallet capture, re-homed onto a synthetic demo address (`Demo7kRz…`) | None — offline |
| `sample.json` | Live 90-day snapshot of the documented public sample wallet `9HCTuTPEiQvkUtLmTZvK6uch4E3pDynwJTbNw6jLhp9z` (chosen for *recent* activity, not fame) | Metered; decode cache makes repeats cheap |

## Regenerate

```bash
cargo test --test demo_fixtures -- --include-ignored
```

`regen_devnet_fixture` is always safe. `regen_sample_fixture` hits the
live API — run it deliberately, then commit the result. Each bundle
carries a `provenance` field the UI displays, so demo data never
pretends to be a live fetch.

# Architecture decision records

One file per decision that shapes more than one platform. Format: **Context** (what exists
and why it is not enough), **Decision**, **Consequences** (costs, limits, what is left out).
Status is `Accepted`, `Proposed` or `Superseded by NNNN`. Number new records in order; do
not rewrite accepted ones — supersede them.

| # | Decision |
| --- | --- |
| [0001](0001-render-time-resolution.md) | One render-time contract (`entries`, `{{…}}`) with four ports and shared fixtures |
| [0002](0002-placement-instances.md) | Per-placement instances: `widgetId#instance` keys |
| [0003](0003-widget-fetched-source.md) | Widgets fetch their own JSON (`source`), cached outside the config map (Superseded by 0008) |
| [0004](0004-live-activities.md) | One live-activity request for iOS, Android and desktop |
| [0005](0005-action-listener-gate.md) | Queued taps wait for a JavaScript listener (Superseded by 0011 and 0012) |
| [0006](0006-mutation-testing.md) | Mutation testing for every language, one tool at a time (Superseded by 0016) |
| [0007](0007-activity-push-env-jsx.md) | Server push for activities, render `env`, JSX authoring, setup assets |
| [0008](0008-defaults-lifecycle-assets-secrets.md) | Bundled defaults, lifecycle events, image store, source secrets, compact activities, device preview |
| [0009](0009-typed-layouts.md) | Typed layouts: one data contract from the app to every binding |
| [0010](0010-controls-standby-quick-actions.md) | Controls (Control Center, Android tiles), StandBy `env`, quick actions on every platform |
| [0011](0011-store-and-delivery-fixes.md) | Store and delivery invariants: locked RMW, freshest-by-nonce, delta writes, gated streams |
| [0012](0012-core-structure.md) | Core structure: one owner per state, one scheduler, one outbox, shared write core |
| [0013](0013-apple-watch-mirror.md) | Apple Watch: the iPhone store mirrored over WatchConnectivity application context, seq / ack, iPhone is the authority |
| [0014](0014-wear-os.md) | Wear OS: the phone store mirrored over the Data Layer (0013 wire plus optional blob, fetch, secrets and activity fields), all groups and placements, ProtoLayout tile, typed complication slot, opt-in modules; Apple Watch parity fixes |
| [0015](0015-stored-value-compression.md) | Every stored value is a deflate envelope `{"n","z"}` with one strict read rule and one codec per port (supersedes 0008 §7); contract v5 entry `values` / `{{entry.…}}` |
| [0016](0016-mutation-testing-local.md) | Mutation testing runs locally, one serial mutator at a time (supersedes 0006) |

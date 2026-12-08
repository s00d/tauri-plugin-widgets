# Image store and secrets

## Images

| Source on `image` | Where |
| --- | --- |
| `systemName` | SF Symbols on Apple; SF→Material / emoji map on Android and desktop; emoji (glyph PNG with feature `rasterize`) on the Widgets Board |
| `data` | Base64 or data URI, everywhere |
| `url` | iOS / macOS: the host prefetches it into `data` on `setWidgetConfig` (feature `image-prefetch`, default); Android downloads it; desktop / Board load it |
| `asset` | Bundle image (Apple asset catalog via `init-ios` / `init-macos --asset file.svg`, Android drawable `res/drawable`), then the image store, then `data`, then `url` |

```ts
import { preloadImages, clearImages } from "tauri-plugin-widgets-api";

const res = await preloadImages([
  { key: "avatar", url: "https://example.com/me.png" },
  { key: "logo", svg: "<svg …/>" },        // feature `rasterize`, else error "unsupported"
  { key: "chart", data: "data:image/png;base64,…", maxBytes: 512_000 },
]);
// per item { key, bytes } or { key, error }; widgets reload when something was stored
await clearImages(["avatar"]); // clearImages() for all
```

- Keys `A-Z a-z 0-9 . _ -`, ≤ 64 chars, case-insensitive. PNG / JPEG / GIF / WebP; 3 MiB per
  image by default, 8 MiB per store (oldest evicted). `{ skipReload: true }` to batch.
- Desktop and Windows have no bundle: `asset` is a store key there (inlined into Board cards).

## Secrets for `source` headers

```ts
import { setWidgetSecret, deleteWidgetSecret } from "tauri-plugin-widgets-api";

declare const token: string;
await setWidgetSecret("api_token", token); // write-only: no getter
// config: source.headers: { Authorization: "Bearer {{secret.api_token}}" }
await deleteWidgetSecret("api_token");
```

```json
{ "plugins": { "widgets": { "secretHosts": ["api.example.com", "*.example.org"] } } }
```

- Sent only to hosts in `plugins.widgets.secretHosts` (app config, JS cannot change it): an
  exact name or `*.domain` for any subdomain (not the domain itself), case and port ignored.
  Other host or no list (the default): nothing is sent, cache kept, `secret-host-not-allowed`.
- `{{secret.NAME}}` only in a `source.headers` value; anywhere else `setWidgetConfig` /
  `validate` refuse it (`secret-outside-headers: <path>`).
- Never returned to JS, logged, traced or stored in a config; the host (not the webview)
  sends the request. Requests with a secret follow no redirects.
- Missing secret: no request, cached response stays, receipt `secret-missing`.
- Names `[A-Za-z0-9_]{1,64}`, values 1–4096 bytes, no control characters (below 0x20, or 0x7F). Setting / deleting refetches.
- Storage: Keychain with the App Group access group (iOS / macOS; Team ID–signed builds
  only, ad-hoc → `unsupported`), Android Keystore AES-GCM, Windows DPAPI, Linux 0600 file.

Docs: https://s00d.github.io/tauri-plugin-widgets/features/images, /features/remote-data#secrets-in-headers

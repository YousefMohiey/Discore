# Reviewed plugin sources

These plugins are MIT OR Apache-2.0 and build against the [extension SDK](../sdk).
The published catalog ships declarative themes only; the prebuilt packages under
`packages/` are test and authoring fixtures, not catalog entries.

| Plugin | What it demonstrates |
| --- | --- |
| [`api-proxy`](api-proxy) | API-only host calls through the bounded `api_proxy` capability |
| [`custom-rpc`](custom-rpc) | Native rich-presence editor, preview, apply/stop and activation restore |
| [`message-delete-protector`](message-delete-protector) | Opt-in activation for host-managed message retention |

Build from `extensions/`:

```sh
cargo build --locked --release --target wasm32-unknown-unknown -p custom-rpc
python pack.py plugins/custom-rpc/manifest.json \
  target/wasm32-unknown-unknown/release/custom_rpc.wasm \
  plugins/packages/custom-rpc.discore-extension
```

Import a package into a development build and review its permissions before
enabling it. Plugins run in the bounded Wasm sandbox and receive no credentials.

# Discore extensions

The extension SDK and the Discore theme catalog. Themes are declarative JSON packages;
plugins can be authored against the [SDK](sdk) and loaded from an external package.

| Path | Contents |
| --- | --- |
| `sdk/` | The extension SDK every plugin builds against |
| `themes/` | Declarative theme packages |
| `previews/` | Catalog preview images |
| `catalog.json` | Generated; never edit by hand |

`catalog.json` lists each package's manifest, exact byte length, SHA-256 hash and an
immutable URL pinned to a full commit on `main`. The client reads it from `main`,
downloads package data only, and verifies every hash before installing. It never
clones this repository or runs build scripts. Capabilities and updates go through the
client's explicit consent flow.

## Publishing a theme

1. Edit a theme under `themes/`. Preserve `manifest.id` and bump `manifest.version`
   for any changed package.
2. Optionally add a PNG preview under `previews/` with the package's file stem.
3. Run `python3 catalog.py --validate` and `python3 test_catalog.py`.
4. After merge, run `catalog.py --commit <full-commit>` to pin the catalog.

Do not commit `catalog.json` changes in a pull request. To check a catalog locally
against its pinned commit, run `python3 catalog.py --check`.

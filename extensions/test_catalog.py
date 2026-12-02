"""Run with python test_catalog.py; no external test dependencies."""
import json

import catalog

theme = (catalog.ROOT / "themes/ocean.discore-extension").read_bytes()
manifest = catalog.validate(theme)
assert manifest["id"] == "discore-ocean"
assert manifest["kind"] == "theme"
assert manifest["author"] == "Discore contributors"
assert manifest["source"] == "https://github.com/YousefMohiey/Discore"

for mutate in (
    lambda p: p["manifest"].update(id="../escape"),
    lambda p: p["manifest"].update(capabilities=["composer"]),
    lambda p: p.update(cover_image=[256]),
    lambda p: p["manifest"].update(source="https://user:secret@example.com"),
    lambda p: p["manifest"].update(source="https://example.org:8443/source"),
):
    invalid = json.loads(theme)
    mutate(invalid)
    try:
        catalog.validate(json.dumps(invalid).encode())
    except ValueError:
        pass
    else:
        raise AssertionError("invalid theme accepted")

pinned = json.loads((catalog.ROOT / "catalog.json").read_bytes())
assert pinned["entries"]
assert all(
    entry["release_url"].startswith(
        f"https://raw.githubusercontent.com/{catalog.REPOSITORY}/"
    )
    for entry in pinned["entries"]
)
print("Theme identity, byte, capability and URL checks passed.")

# Catalog previews

Every current theme package has a hash-pinned PNG preview under 256 KiB.

- `ocean.png` is the original synthetic native Ocean-theme screenshot.
- `forest-piano.png` and `soft-white.png` are 640x360 downscaled copies of their
  packaged covers, retaining the artwork's existing package provenance and terms.
- Other theme previews render the synthetic workspace with the corresponding packaged
  theme applied in dark mode.

Previews are captures of the actual egui framebuffer, not drawn mockups or OS
window-capture evidence. Package bytes are unchanged. To replace a preview, commit its
PNG and regenerate the catalog as described in the [extensions README](../README.md) so
its URL, SHA-256, and byte count stay pinned.

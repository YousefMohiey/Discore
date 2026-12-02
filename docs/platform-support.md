# Platform support

Discore targets Windows x64 and Windows on ARM64.

## Window size and placement

Normal window size is saved in logical pixels in the device-local SQLite preferences.
Outer position is saved in physical pixels; disconnected-monitor positions are ignored.
Restoration fits the complete outer window to the selected monitor's dimensions, shrinking
it and moving it inward when the display has become smaller. The normal minimum size is
relaxed if necessary to fit that display and recalculated when the window moves or its
native scale changes. Minimized, hidden, maximized and fullscreen states do not replace
normal geometry, and closing frames do not overwrite the saved geometry. A changed
placement is saved once it has been stable for at least 500 ms. The offline `--demo`
ignores saved geometry and does not save its window state.

## Graphics

Windows defaults to DirectX 12 to avoid reported startup access violations in Intel's
Vulkan driver (`igvk64.dll`). The existing `WGPU_BACKEND` environment override remains
available (for example, `dx12` or `vulkan`). General → Graphics also offers a Graphics API
picker with Automatic and the compiled Windows backends; an installed driver and a
presentable adapter are still required. The device-local choice is saved in SQLite and
applies on the next launch. `WGPU_BACKEND` takes precedence over the saved API and disables
the picker for that launch. Adapter selection prefers a real GPU over a software rasterizer;
WARP is available as Direct3D's software adapter.

## Build and runtime support

The supported package is the Windows x64 build produced by `cargo xtask package`. It needs
WebView2 at runtime and the Visual C++ runtime. Windows on ARM64 is built by the release
workflow but is not certified. Windows signing is not configured in the release workflow;
a rebuilt installer still needs vendor scanning and can receive reputation or antivirus
warnings. Installer creation, native Save As, authentication, physical audio and
accessibility are verified separately before a stable release.

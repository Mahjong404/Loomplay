# Upstream Dependencies, Patches & Licenses

- **Project License**: [MIT + No Capture License (MITNC-1.1)](../../LICENSE) (`SPDX-License-Identifier: LicenseRef-MITNC-1.1`)
- **GPUI Baseline**: `ELY-Open-Source/ely-gpui-pre` (`gpui = "=0.3.0"`, `rev = ade769f7d412d659060cad217ebc63d29b592494`); zero edits to `gpui` core and no `Ely-GPUI-Components` dependency.
- **Local Renderer Patch**: `vendor-gpui/gpui_renderer_d3d11/` (retaining upstream Apache-2.0 `LICENSE-APACHE`) with minimal hooks in existing files plus standalone `src/video_layer.rs`.
- **Media Engine**: dynamically loads `libmpv-2.dll` (`v0.42.0+` native `MPV_RENDER_API_TYPE_D3D11` + `gpu-next`), zero edits to mpv source.

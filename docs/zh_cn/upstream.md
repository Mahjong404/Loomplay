# 上游依赖、补丁与许可证

- **项目许可证**：[MIT + No Capture License (MITNC-1.1)](../../LICENSE)（`SPDX-License-Identifier: LicenseRef-MITNC-1.1`）
- **GPUI 基线**：`ELY-Open-Source/ely-gpui-pre`（`gpui = "=0.3.0"`，`rev = ade769f7d412d659060cad217ebc63d29b592494`）；零修改 `gpui` 核心 crate，不引入 `Ely-GPUI-Components`。
- **本地渲染补丁**：`vendor-gpui/gpui_renderer_d3d11/`（保留上游 Apache-2.0 许可 `LICENSE-APACHE`），仅在既存文件新增最小钩子并附独立 `src/video_layer.rs`。
- **媒体内核**：运行时动态加载 `libmpv-2.dll`（`v0.42.0+` 原生 `MPV_RENDER_API_TYPE_D3D11` + `gpu-next`），零修改 mpv 源码。

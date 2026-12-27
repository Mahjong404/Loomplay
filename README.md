# Loomplay

Loomplay 是一款基于 **Rust + GPUI + libmpv (`d3d11:gpu-next`)** 构建的原生桌面媒体播放器，隶属 **LoomFamily** 产品矩阵。

## 核心特点

- **原生 `gpu-next` 画质与开放能力**：直接驱动 `libmpv` D3D11 `gpu-next` 渲染管线，支持硬件解码、HDR 色调映射、GLSL 超分着色器（Anime4K / ArtCNN / CuNNy / FSRCNNX 等）与高刷插帧。
- **零拷贝自合成与实时视频毛玻璃**：通过同 DXGI LUID 双独立 `ID3D11Device` 与 3 槽共享纹理在 GPUI 窗口内直接合成视频层，按需提供实时视频背景毛玻璃悬浮 HUD。
- **专注观影的单播放页体验**：支持标准、宽屏、窗口铺满、真全屏与单窗置顶小窗，整合选集、本地弹幕、双字幕与画质增强控制。
- **轻量、隔离与可控**：纯 Rust + GPUI 原生实现，独立隔离配置与缓存目录，不干扰系统现有播放器环境。

## 文档

详细技术与使用文档见 [docs/README.md](docs/README.md)。

## License

本项目采用 [MIT + No Capture License (MITNC-1.1)](LICENSE)（`SPDX-License-Identifier: LicenseRef-MITNC-1.1`）。  
`vendor-gpui/gpui_renderer_d3d11/` 保留上游 Apache-2.0 许可声明。

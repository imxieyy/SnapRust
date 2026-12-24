# Windows 开发预览

当前入口一次打开一张本地 PNG，方便在 Windows 上验证共享编辑器和文件导出。程序不会自动截图、注册热键或常驻托盘。完整截图功能仍在 macOS 版中提供。

## 在 Windows x64 上运行

1. 安装近期稳定版 Rust，选择 `x86_64-pc-windows-msvc` 工具链，包含 rustfmt 和 Clippy。
2. 在 Visual Studio Build Tools 中安装「使用 C++ 的桌面开发」、MSVC x64 工具和 Windows 10 或 11 SDK。GPUI 的 Direct3D 11 渲染器需要 SDK 中的 `fxc.exe`。
3. 打开 x64 Developer PowerShell，切到解压后的项目根目录。确认这里同时有 `Cargo.toml`、`Cargo.lock` 和 `crates` 目录。首次构建需要下载依赖。

```powershell
rustc -vV
cargo test --locked -p snaprust-core
cargo run --locked -p snaprust -- .\docs\images\editor.png
```

示例文件是一张 1120 × 700 的不透明 PNG。去掉 `--` 及其后的路径可以打开文件选择器。中文路径和带空格的文件名可以用双引号包起来。完成编辑并退出后执行完整检查。

```powershell
.\scripts\check-windows.ps1
```

[检查脚本](../scripts/check-windows.ps1) 会依次执行格式检查、工作区测试、Clippy 和 Release 构建。默认产物在 `target\release\snaprust.exe`。如果系统找不到着色器编译器，可以在当前 PowerShell 会话中指定它的完整路径，再运行构建。

```powershell
$fxc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\fxc.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $fxc) { throw "请安装包含 fxc.exe 的 Windows SDK" }
$env:GPUI_FXC_PATH = $fxc.FullName
```

在 Mac 上对 Windows 目标执行 `cargo check` 可以检查类型和条件编译。GPUI 在这种调试构建中使用占位着色器。生成可运行的程序、验证 GPU 绘制和测试系统对话框都需要在 Windows 上完成。

## 实机验收清单

| 操作 | 预期结果 |
|---|---|
| 打开示例，调整选区，按 R、E、A、B、M、X | 分别可画矩形、椭圆、箭头、画笔、马赛克和实色遮盖。标注与光标对齐 |
| 按 Ctrl+Z、Ctrl+Shift+Z 或 Ctrl+Y | 每次撤销或恢复一条标注 |
| 按 Ctrl+S，先取消再另存到新的中文文件名 | 取消后保留编辑内容。另存成功后关闭窗口。导出像素尺寸等于选区尺寸，图片不含工具栏 |
| 在不同缩放比例的屏幕上测试狭长和宽幅图片 | 预览保持长宽比，选区手柄、取色点和导出位置一致 |
| 按 T、O、P 或点对应图标 | 工具不可用，保留当前编辑状态 |
| 按 Esc 或取消文件选择 | 退出预览，不写入文件或剪贴板 |
| 经允许后在隔离剪贴板中测试 Ctrl+C 和 C | 前者写入图片，后者写入十六进制色值。复制图片时，编码期间出现的新剪贴板内容应优先保留 |

文件预览只接受不含透明像素的 PNG。单边上限为 16,384 像素。解码缓冲与必要的 RGBA 转换缓冲合计预算为 256 MiB，进程和显存的总用量还包括预览纹理等资源。保存时需使用以 `.png` 结尾的文件名。剪贴板图片当前使用注册格式 `PNG`，只接受传统 DIB 位图的应用可能无法粘贴。

## 后续开发顺序

1. **托盘和截图**　在 [Windows 后端](../src/platform/windows/mod.rs) 接入托盘、系统热键和透明选区窗口。先验证 Control + 1 仅显示选择层，确认后再通过 Windows Graphics Capture 等系统接口获取一帧。按 [CaptureRequest](../crates/snaprust-core/src/actions.rs) 区分选区、整屏和重新抓取，取消也要结束对应请求。实测混合 DPI、外接屏负原点、显示器断开和权限失败。
2. **贴图和复制**　接入独立置顶窗口。保留原始像素，只调整展示尺寸和透明度。验证多贴图焦点交接、Esc 只关闭当前贴图，以及常用目标软件对 PNG 和 DIB 的兼容性。
3. **原地文字与识别**　接入原生输入法组合、文字测量和绘制，验证中文候选与导出位置。评估本地 OCR 的语言包、选字框和识别精度，复用会话编号丢弃迟到结果。再补齐二维码、隐私遮盖、快捷键设置和历史。
4. **发布验证**　先在 Windows 上测量常驻内存、截图延迟、贴图首帧、OCR 结果窗口和总内存峰值，再按数据优化并准备安装包。macOS 的耗时和内存数据不能推算 Windows 表现。

[源码导读](architecture.md) 汇总了共享编辑器、平台接口和图像所有权的调用关系。

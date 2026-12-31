# SnapRust

SnapRust 是一款用 Rust 和 GPUI 开发的本地截图工具，支持 macOS 和 Windows。按 **Control + 1** 框选，按 **P** 把截图贴在其他窗口上方，切换应用时也能对照查看。

长图拼接、文字识别和二维码识别都在本机完成。无需登录，不上传截图，不记录截图历史。

[下载与安装](#下载与安装) · [快速上手](#快速上手) · [常用操作](#常用操作) · [快捷键与工具栏](#快捷键与工具栏) · [从源码构建](#从源码构建)

![SnapRust 截图编辑器，用矩形标出发车时间，用实色遮盖敏感信息](docs/images/editor.png)

## 下载与安装

| 系统 | 下载 1.0.0 | 安装方法 |
| --- | --- | --- |
| macOS 14 及以上，Apple 芯片 | [DMG 安装包](https://github.com/imxieyy/SnapRust/releases/download/v1.0.0/SnapRust-1.0.0-arm64.dmg) | 打开 DMG，将 SnapRust 拖入「应用程序」，从那里启动 |
| Windows x64 | [EXE 安装包](https://github.com/imxieyy/SnapRust/releases/download/v1.0.0/SnapRust-1.0.0-Windows-x64-Setup.exe) | 双击安装，从开始菜单启动 |
| Windows x64 | [免安装 ZIP](https://github.com/imxieyy/SnapRust/releases/download/v1.0.0/SnapRust-1.0.0-Windows-x64-Portable.zip) | 完整解压，双击 `snaprust.exe` |
| Windows x64 | [MSI 安装包](https://github.com/imxieyy/SnapRust/releases/download/v1.0.0/SnapRust-1.0.0-Windows-x64.msi) | 使用 Windows Installer 为当前用户安装 |

Windows 三种下载任选其一。macOS 应用采用本地临时签名，未经 Apple 公证。Windows 程序尚未签名。首次打开时系统可能提示安全警告，可在 [GitHub 发布页](https://github.com/imxieyy/SnapRust/releases/tag/v1.0.0) 核对 SHA-256 校验值并下载对应源码。

## 快速上手

启动后，SnapRust 常驻 macOS 菜单栏或 Windows 系统托盘。

1. **选范围**　把鼠标移到目标屏幕，按 `Control + 1` 或从菜单启动自由框选。灰色单线十字贯穿当前屏幕，交点跟随鼠标。拖出矩形或单击高亮窗口，确认后才截取所选区域，十字线不会入图。按 `Esc` 或右击可取消。
2. **加标注**　按 `T`，点一下图中要写字的位置，输入中可以直接换颜色和字号，按回车确认。画到一半按 `Esc` 只取消当前笔画。也可以按 `R` 框出重点，或按 `A` 画箭头。
3. **贴图、复制或保存**　按 `P` 贴到桌面，按回车复制图片，或按 `⌘ S`（Windows 用 `Ctrl + S`）保存 PNG。贴图不改写剪贴板，取消保存后可以继续编辑。

开始框选后，屏幕左下角会用纯文字列出操作提示，每个快捷键一行。拖动时提示会让开鼠标，松开后换成当前可用的编辑快捷键。提示不会出现在复制、保存或贴图的结果中。

**macOS 首次截图**　按系统提示前往「系统设置 → 隐私与安全性 → 屏幕与系统音频录制」，允许 SnapRust 并按提示重新打开。想先试试编辑器，可以选择「打开 SnapRust → … → 示例练习」，用上图中的车票练习，无需屏幕录制权限。

### 从菜单直接操作

| 想做什么 | macOS 单击或右击菜单栏图标 | Windows 右击托盘图标 |
| --- | --- | --- |
| 自由框选 | 截图（自由框选） | 区域截图，也可直接单击托盘图标 |
| 截取鼠标所在的整块屏幕 | 全屏截图 | 截取当前显示器 |
| 框住文字，复制其中几行 | OCR 识别文字 | OCR 识别文字 |
| 框住二维码，查看内容 | 识别二维码 | 识别二维码 |

全屏截图会直接进入编辑器，一次截取一块显示器。OCR 和二维码都能直接框选识别，无需先截图。二维码中的网址不会自动打开。

macOS 选择「打开 SnapRust」可调出浮动工具栏，悬停查看名称和快捷键。Windows 可从托盘选择「打开 PNG…」编辑已有图片。

![macOS 浮动工具栏，依次提供截图、贴图、复制、保存、OCR、文字、全屏、取色、二维码、长截图、贴图显隐和设置](docs/images/toolbar.png)

## 常用操作

### 用 Esc 取消

按一次 `Esc` 取消当前操作。正在拖选、绘制或输入时，保留之前的截图和标注。处于普通编辑状态时再按一次即可退出。macOS 还支持在独立 OCR 等待期间、编辑器识别和图片复制写入剪贴板前取消。已确认的文件写入会完成。

### 贴图

按 `P` 后拖动贴图可移动位置，滚轮缩放。按住 `Option`（Windows 用 `Ctrl`）滚动可调透明度，双击还原。右击贴图可复制或另存，显示大小和透明度不影响导出原图。

想把贴图和旁边的内容截在一起，先摆好贴图，再按 `Control + 1` 一起框选。新截图会保留贴图当前的大小、位置和透明度。隐藏的贴图不会入图。

点击贴图后，macOS 用 `⌘ C` 复制原图、`⌘ S` 另存、`⌘ 0` 还原大小和透明度。Windows 用 `Ctrl` 搭配同一个按键。

按 `Esc` 关闭刚贴出的图片。有多张贴图时，先点一下要关闭的那张，再按 `Esc`。要暂时隐藏或恢复所有贴图，macOS 按 `Control + Option + H`，Windows 按 `Ctrl + Alt + H`。只要还有贴图可见，按一次会先全部隐藏。全部隐藏后再按一次才会恢复。

### 识别文字和二维码

- **已经在编辑截图**　按 `O`，像在文档里一样拖过需要的文字。松手后识别高亮部分，按 `⌘ C` 或 `Ctrl + C` 复制。按 `⌘ A` 或 `Ctrl + A` 识别整个选区。结果窗口默认不选中文字，需要复制全部时再按一次全选。按 `Esc` 返回编辑，已有标注会保留。
- **直接从菜单识别**　选择「OCR 识别文字」并框选范围，在结果窗口拖选需要的文字，点「复制所选」。Windows 使用系统已安装的 OCR 语言组件。
- **读取二维码**　按 `Q` 读取截图中的二维码，或从菜单选择「识别二维码」后框住完整图案。

### 手动滚动长截图

1. 框住网页或文档正文，避开固定侧栏和浮窗。按 `L` 启动长截图。请先拼接再标注，已有标注需先撤销或删除。
2. 将鼠标移到选区内，向下滚动，让前后画面重叠约一半。控制条上的高度每次增加都表示拼接成功。如果提示「未对齐，请回滚」，往上滚回上次接上的位置，再小幅向下滚动。
3. 高度增加后停稳，点 ✓ 查看长图。按空格切换全览和细节，检查接缝后即可标注、保存、复制或贴图。如果没有拼接到新内容，点 ✓ 会保留原图并显示提示。macOS 上可直接按 `Esc` 取消拼接并回到原截图。滚到页尾、达到上限，或点 ✓ 后尚在处理末帧时都可以取消。

采集期间只重复读取固定选区，请保持窗口位置和缩放不变。选区至少为 64 × 96 像素，长图单边最多 16,000 像素，未压缩像素数据最多 64 MiB。约 60 秒没有新增内容时自动停止。

### 标注和修改

| 操作 | 默认按键或手势 |
| --- | --- |
| 画图或取色 | `R` 矩形、`E` 椭圆、`B` 画笔、`A` 箭头、`I` 复制标注后画面的十六进制色值 |
| 输入文字 | `T` 后点击图片，`Shift + 回车` 换行，双击已有文字重新编辑 |
| 移动和调整 | 按 `V` 后拖动标注，拖空白处移动选区。蓝色圆点调整标注，白色方块调整选区 |
| 微调或删除 | 方向键微调 1 像素，按住 `Shift` 微调 10 像素，`Delete` 删除选中的标注 |
| 撤销和重做 | macOS 用 `⌘ Z` 和 `⇧ ⌘ Z`，Windows 用 `Ctrl + Z` 和 `Ctrl + Shift + Z` |
| 遮盖信息 | 按 `X` 选色，再拖出实色遮盖框。按 `V` 选中已有遮盖框可改色。`M` 添加马赛克 |

输入文字期间，工具栏的撤销和重做只影响正在输入的这段文字。实色遮盖、画笔、文字和形状共用同一套 12 色色板。遮盖的填充色单独记忆，切换工具时会保留。

**分享前请检查敏感信息。** 马赛克下的内容仍可能被辨认，建议按 `X` 用实色完全盖住。复制、保存和贴图都会把标注合成到图片里，重新打开 PNG 后无法单独修改这些标注。

## 快捷键与工具栏

从菜单栏或托盘打开「设置」。默认只启用两个全局快捷键，分别用于自由截图和隐藏或恢复全部贴图。截图键被占用时，仍可从菜单启动截图。macOS 还会尝试备用键 `Control + Option + 2`，Windows 可在释放按键后右击托盘图标重试。

- **工具栏顺序**　截图后，选区工具栏最右边是贴图，往左依次是复制和保存。右击图标，再点目标位置，或用左右方向键移动。按回车或 `Esc` 结束排序。已有自定义顺序会保留，点「恢复本栏默认」可切换到默认布局，快捷键不变。
- **全局快捷键**　可单独启用全屏截图、OCR、长截图等操作。例如给全屏截图启用推荐键 `Control + Shift + 1`。「补齐推荐键」会保留已有设置并跳过冲突。
- **截图编辑**　可修改编辑器内的按键。macOS 点击键位录制，Windows 双击对应行录制。「操作速查」列出了固定按键和手势。

[查看工具栏排序](docs/images/toolbar-order.png) · [查看全局快捷键](docs/images/shortcuts.png) · [Windows 使用说明](docs/windows.md) · [Windows 已知问题与回归清单](docs/windows-regression.md)

## 从源码构建

使用近期稳定版 Rust 和仓库中的 `Cargo.lock`。共享编辑逻辑位于 [snaprust-core](crates/snaprust-core/src/lib.rs)，可单独运行 `cargo test --locked -p snaprust-core`。

**macOS** 需要 Apple 芯片、Apple Command Line Tools 和 macOS 14 或更高版本的 SDK。在图形会话中运行检查，随后构建并启动应用。

```sh
./scripts/check.sh --visual
./scripts/package.sh
open dist/SnapRust.app
```

**Windows x64** 需要 Rust MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。按 [Windows 构建说明](docs/windows.md#从源码运行-windows-x64-版) 配置后，在项目根目录打开 x64 Developer PowerShell。

```powershell
.\scripts\check-windows.ps1
.\target\release\snaprust.exe
```

[参与开发](CONTRIBUTING.md) · [源码导读](docs/architecture.md) · [需求与验收](docs/requirements.md)

## 开源许可

Copyright © 2026 imxieyy

SnapRust 和 `snaprust-core` 采用 [GPL-3.0-only](LICENSE)。第三方组件的许可和版权信息见 [第三方声明](THIRD_PARTY_NOTICES.txt)。

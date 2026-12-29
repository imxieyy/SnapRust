# 参与 SnapRust 开发

项目使用近期稳定版 Rust 和 Cargo 工作区，依赖版本由 `Cargo.lock` 固定。根目录是桌面程序 `snaprust`。不依赖 GPUI 的编辑逻辑放在 [snaprust-core](crates/snaprust-core/src/lib.rs)，可单独编译和测试。

```sh
cargo test --locked -p snaprust-core
```

在 macOS 上也可以用 `./scripts/check.sh --core` 检查核心库的格式、测试和 Clippy。Windows 使用 MSVC 和 Windows SDK，在开发者 PowerShell 中执行 `.\scripts\check-windows.ps1`。托盘、框选、文件编辑及保存耗时的验证方法见 [Windows 开发预览](docs/windows.md)。以下窗口和性能检查面向 macOS，验证环境为安装了 Apple Command Line Tools 的 Apple Silicon Mac。

日常开发沿用当前版本和构建号。发布时核对 Cargo.toml、Cargo.lock 中的 snaprust 版本与 scripts/Info.plist 的 CFBundleShortVersionString 一致。重新签名可能导致 macOS 重新请求权限，测试时复用已授权的应用包。

## 许可与发布

本项目采用 [GPL-3.0-only](LICENSE)。引入第三方代码、图标或其他资源时，请记录来源和适用许可。更换依赖、目标平台或 Rust 工具链时，核对两个平台的实际依赖和随附声明，更新 [第三方许可文件](THIRD_PARTY_NOTICES.txt)。

维护者在发布所用的 Rust 工具链下运行以下命令。生成脚本需要 Python 3.11 以上版本、Rust 自带的标准库版权清单和网络连接。日常构建直接使用仓库内的声明文件。

```sh
python scripts/third-party-notices.py
python scripts/third-party-notices.py --check
```

脚本合并 Windows x64 和 macOS arm64 的 Cargo 依赖，保留构建依赖，排除仅用于测试的依赖。请复核新组件的许可、额外声明和非 Cargo 资源。若补充许可的上游文件发生变化，先核对正文及来源，再更新脚本中的校验值。

制作发布包时，确认程序随附 `LICENSE` 和 `THIRD_PARTY_NOTICES.txt`。Windows 将它们放在主程序旁，macOS 放在 `SnapRust.app/Contents/Resources`。在下载链接旁按平台提供可免费下载的相应完整源码，包含构建脚本和锁定依赖的获取方式。更新同版本的安装包时同步更新源码链接与校验值，保留历史构建对应的源码。若标签指向其他提交，请明确链接实际构建所用的提交和源码归档。

## 第一次运行 macOS 版

```sh
cargo run --locked -p snaprust
```

默认启动只显示菜单栏图标。从菜单栏选择「打开 SnapRust」，点击浮动条的「… → 示例练习」，框选车票，按 T 并点选区内的位置添加文字，按 P 贴图，再按 Esc 关闭。该路径不需要屏幕录制权限。

[源码导读](docs/architecture.md) 从一次截图讲到窗口焦点交接。[需求与验收](docs/requirements.md) 记录用户可见的行为。

## macOS 本地检查

```sh
./scripts/check.sh
./scripts/check.sh --visual
./scripts/package.sh
```

- 第一条运行格式、Rust 测试、Clippy、原生编译检查、图标脚本类型检查，以及贴图、原地文字输入、OCR 选字、长截图控制条和快捷键回归测试。按键测试使用内存配置和隔离窗口，不改动实际系统热键。
- 第二条包含第一条的检查，另外在隐藏窗口上验证状态栏识别命令、工具条点击、标注、撤销、OCR、二维码、长截图入口和长图预览。设置窗口用隔离配置渲染工具栏顺序、全局快捷键、截图编辑和操作速查四页的浅色及深色预览。预览文件保存在 Cargo 的目标目录。运行需要可用的 macOS 图形会话。
- 第三条构建并验证签名，默认输出到 `dist/SnapRust.app`。可传入其他输出目录。已有同标识应用会被替换，测试版和日常使用版宜分开放置。

### 制作 macOS 安装包

在 Apple 芯片 Mac 上使用 Python 3 和 `dmgbuild`。以下命令在独立环境中安装打包工具，使用与应用相同的版本号生成 DMG。

```sh
python3 -m venv target/dmg-env
target/dmg-env/bin/python -m pip install dmgbuild==2.0.0
DMGBUILD="$PWD/target/dmg-env/bin/dmgbuild" ./scripts/package-dmg.sh
```

默认输出到 `dist/`，也可给脚本传入其他输出目录。脚本拒绝覆盖同名安装包。它在临时目录构建和签名应用，结束时清理副本。设置 `SNAPRUST_APP` 可以复用已验证的同版本、同构建号的 `SnapRust.app`，发布者需另行核对该文件对应的提交。

打包脚本仅缩小挂载卷图标，保留应用原图标和许可文件。DMG 使用 ULMO 压缩，创建后只读挂载，验证安装链接、应用文件和签名，弹出后输出 SHA-256。发布前请在目标系统验证挂载与拖动安装，记录压缩包大小及安装后的应用大小。

### 中文输入法回归

离屏检查覆盖焦点请求和文字组合协议。验证真实候选窗时，先让其他应用处于前台，在已授权的 SnapRust 中按 Control + 1 框选，点 T 后点选区内的输入位置。

- 用豆包拼音中文模式立即输入 `nihao`，确认首字母进入候选，空格选出“你好”，回车提交一条标注。
- 再次输入拼音，在候选出现时按 Esc 取消拼音，再按 Esc 取消本段。先前的标注应保留。
- 关闭截图后检查焦点是否回到原应用。另测提交后直接贴图，按 Esc 应只关闭当前贴图。

### 长截图回归

`cargo test --locked -p snaprust-core scroll::` 使用合成图核对拼接像素、固定页眉页脚、滚动条、文字边缘微小色差、重复纹理、反向滚动和长度上限。macOS 的 `./tests/scroll_capture.sh` 用隐藏窗口验证边框、按钮、会话编号和恢复逻辑。两项都不抓取桌面。

实机验收需先明确允许采集的区域。使用带行号的本地测试文档，关闭通知，避免其他窗口遮挡。按 Control + 1 框选正文，启动长截图，手动向下滚动并保留重叠。分别检查以下场景。

- 停顿时高度不变。跳过一整屏时不强行拼接，回滚到上一段附近后可继续。
- 取消返回原截图。完成后用空格切换全览和细节，滚动核对首尾及接缝处的行号，检查是否有漏行、重行或工具条残影。
- 在长图末段手动添加实色遮盖和马赛克，检查撤销、重做、贴图及导出位置。记录原图尺寸和平台，分别报告 macOS 实机、Windows 实机及跨目标类型检查结果。

## 修改约定

把与布局无关的规则放在普通 Rust 类型中，优先为这些规则增加小测试。编辑器快捷键和按钮共用 `Action`。平台差异通过 [平台接口](src/platform.rs) 和各自的后端处理，未接入的功能在工具栏和快捷键中同步禁用。修改 macOS 原生函数时同步更新 `native/macos/SnapRust.h` 与 `src/platform/macos/ffi.rs`，交代线程和内存所有权。新增原生实现文件还要加入 `build.rs`。

改动涉及真实截图、剪贴板、跨屏或窗口焦点时，记录手动验证的操作系统版本、显示器和复现步骤。提交样例用非敏感内容，日志中不要包含截图、OCR 原文或剪贴板内容。

提交说明应包含改动动机、预期行为和实际检查结果。界面改动附上前后对比图；遇到无法验证的步骤，写清限制。


## 复现局部预览测量

```sh
cargo test --release --locked -p snaprust compare_preview -- --ignored --nocapture
```

可设置 `SNAP_INPUT` 指向一张 2940 × 1912 的非敏感 PNG，未指定时自动生成相同尺寸的图。对照路径和局部预览交替执行，预热 5 帧后各采样 60 帧。只计 CPU 上的裁切、绘制和 GPUI 纹理数据准备。窗口显示、系统截图、GPU 呈现与首次 OCR 不在计时区间。

## 单独测量框选层的显示延迟

在可用的 macOS 图形会话中运行下列命令。两种模式都会打开真实的透明选区面板，并将面板的确认操作转为取消，不读取桌面像素、注册备用键或访问剪贴板。

```sh
cargo build --locked --release -p snaprust
./target/release/snaprust --measure-picker
```

自动模式从应用收到截图命令的入口计时，连续三次输出 `command_to_picker_ms`。它不产生键盘事件。首次打开和后续打开要分开记录。

测量系统快捷键时，先确认没有其他 SnapRust 实例正在使用 Control + 1。运行以下命令，在看到 `waiting_for=Control+1` 后的 30 秒内按一次 Control + 1。

```sh
./target/release/snaprust --measure-hotkey
```

手动模式临时独占该热键，结束时释放。发现已有实例或按键被占用时直接退出。只有成功收到真实 Carbon 热键事件时才输出从事件时间戳起算的 `hotkey_to_picker_ms`。两种模式的终点均为首次观察到 AppKit 窗口可见且内容图层已经提交，含约 2 ms 的检查间隔和系统调度等待。该指标不包含显示器物理扫描时间。

## macOS 菜单栏空闲复测

[1.0.0 同机实测与延迟分析](docs/macos-idle.md)

使用正常启动的同一个应用进程，记录初始物理占用。在同一显示器上按 Control + 1，选择一块区域并关闭编辑器。分别在 1 秒内及 7 秒后再次操作。比较每次命令到框选可见、确认到编辑器可见的时间，以及窗口关闭 5 秒和 8 秒后的占用。贴图测试需先隐藏 5 秒、恢复后再关闭。采样时对同一时刻的菜单栏进程、界面子进程和 OCR 孙进程的 `ri_phys_footprint` 求和。

下方独立诊断模式直接驱动编辑器和识别，适合对比各阶段处理时间。它们不经过菜单栏的进程回收机制，退出前的内存不能代表日常常驻值。用户实际屏幕只能在明确授权后采集。

## 实机测量截图、OCR 和贴图

只有在用户明确允许采集当前屏幕时才运行。先将非敏感的文字资料显示在目标屏幕，把鼠标移到该屏幕。测试期间会弹出真实的框选、OCR 和贴图窗口。请勿在这段时间输入或点击。诊断进程会自行退出，原有菜单栏应用可以保持运行。

```sh
metrics_dir="$(mktemp -d)"
open -n -W --stdout "$metrics_dir/timing.csv" --stderr "$metrics_dir/status.log" ./dist/SnapRust.app --args --measure-live
```

将上面的应用路径替换为已获授权的包。普通启动不会测量。为和历史数据对照，`--measure-live` 仍先抓取显示器，再交替使用中间 60% 宽高和全屏，共 6 轮。这个诊断不代表 Control + 1 进入实时框选的耗时。每轮都新建编辑器、调用 Vision、关闭结果并贴图。诊断只输出数字和阶段状态，不保存截图和识别文字，也不读取或改写剪贴板。

- CSV 中带 `_us` 的列均为微秒。`capture` 和 `editor` 从发起截图开始，分别计至收到冻结图和编辑器窗口可见。
- `ocr_submit`、`ocr_result`、`ocr_sheet` 都从触发识别开始，分别计至任务提交、回调送达、结果窗口可见。结果包含窗口展示等待。各列不可相加。
- `pin_submit` 和 `pin_drawn` 从触发贴图开始，分别计至创建操作返回和贴图已执行绘制且可见。窗口检测有调度误差，不代表显示器实际刷新时间。
- 单独记录新构建首次触发 Vision 的耗时。独立 OCR 在框选时准备模型，计时从确认区域开始。完整选区诊断直接提交识别。短时间内连续截图还可能复用准备好的进程。比较前后版本时保持相同操作顺序和停留时间。
- 日志中 `physical_bytes` 和 `peak_bytes` 只统计主进程。对比优化前后时，应在每个采样时点把主进程与本次 OCR 子进程的物理内存相加，再求峰值。诊断没有注册全局热键。若提示 `screen_permission_required`，请在系统设置中为这份应用授权。只统计实际完成的轮次，同时报告中断原因。

### 分别测量 OCR

使用上面的已授权应用和启动命令，将最后的参数替换为以下任一项，同时更换输出文件名以保留各组结果。

- `--measure-ocr` 连续三次启动独立 OCR。等待真实选区窗口出现后确认屏幕中间 60% 宽高的区域。日志记录系统返回的图像尺寸。耗时从确认区域开始，包含区域截图。
- `--measure-text` 连续三次打开真实屏幕截图，先定位文字，再自动选择靠近中间的一行。只计定位与所选文字识别，不执行复制。屏幕中需有清晰、足够长的文本行。
- `--measure-live` 用完整选区识别加贴图，便于和优化前比较。每轮都创建新的冻结图，独立 OCR 和直接选字的计时应分开报告。

[长截图、贴图与整体性能实测](docs/macos-scroll-performance.md)

[1.0.0 OCR、内存和框选延迟实测](docs/macos-performance-1.0.0.md)

[0.1.8 同版本实机对照](docs/ocr-performance.md)

[0.1.8 内存优化候选记录](docs/memory-300.md) 包含单批实测、性能取舍和待验证项目。

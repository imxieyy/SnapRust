# Windows 开发预览

双击 `snaprust.exe` 后常驻系统托盘，默认按 **Ctrl + 1** 或单击托盘图标开始截图。右键图标可截取当前显示器、框选识别文字或二维码、打开 PNG、管理贴图、设置快捷键或退出。快捷键被占用时可单击图标截图，释放组合键后右键重试。单独打开 PNG 时不启动托盘、不注册全局快捷键。

空闲时只有托盘进程。截图或打开托盘菜单时，同一个程序会按需启动一个界面进程，任务管理器中可暂时看到两个 `snaprust.exe`。最后一个窗口关闭且相关任务完成约 4 秒后，界面进程退出。继续截图时自动重建。贴图在关闭前始终保留，隐藏贴图仍占用内存。

当前源码支持手动滚动长截图。原生采集、控制条、长图编辑与导出已在 Windows 11 x64 上实测，详见[长截图验证记录](windows-performance.md#手动滚动长截图)。早期 1.0.0 发布包可能没有这个入口。

## 本轮回归测试

按 [历史问题与 Windows 复测清单](windows-regression.md) 构建并验证最新源码。优先复测文档持有焦点时按 Esc、贴图再次入图、外接屏断开及取消后的异步结果。

## 下载安装

在 [SnapRust 1.0.0 发布页](https://github.com/imxieyy/SnapRust/releases/tag/v1.0.0) 选择一个文件名含 Windows-x64 的安装包或便携包。发布包无需安装 Rust、Visual Studio 或 WiX。文件尚未签名，可用 `Get-FileHash` 将下载文件的 SHA-256 与发布页核对。

- **Portable.zip** 解压到新文件夹，双击 `snaprust.exe`。不创建开始菜单快捷方式。更新或移除前从托盘退出，并保留自行保存的图片。便携版与安装版共用当前用户的快捷键设置。
- **Setup.exe** 双击后确认安装。它包含完整的 MSI，可离线安装。静默安装可传入 `/quiet`。
- **.msi** 通过 Windows Installer 安装。静默安装可用 `msiexec.exe /i "SnapRust-1.0.0-Windows-x64.msi" /qn /norestart`。

EXE 和 MSI 共用同一个安装记录，安装到 `%LOCALAPPDATA%\Programs\SnapRust`。从开始菜单启动，在系统设置的「已安装的应用」里卸载。更新前请先从托盘退出。即使版本号仍为 1.0.0，也可以运行重新下载的 EXE 或 MSI 覆盖更新。如果曾用开发包里的「安装.cmd」安装，请先使用原包的「卸载.cmd」卸载，避免与新安装包冲突。

## 从源码运行 Windows x64 版

1. 安装近期稳定版 Rust，选择 `x86_64-pc-windows-msvc` 工具链，包含 rustfmt 和 Clippy。
2. 在 Visual Studio Build Tools 中安装「使用 C++ 的桌面开发」、MSVC x64 工具和 Windows 10 或 11 SDK。GPUI 的 Direct3D 11 渲染器需要 SDK 中的 `fxc.exe`。
3. 打开 x64 Developer PowerShell，切到解压后的项目根目录。确认这里同时有 `Cargo.toml`、`Cargo.lock` 和 `crates` 目录。首次构建需要下载依赖。

```powershell
rustc -vV
cargo test --locked -p snaprust-core
cargo run --locked --release -p snaprust
# 仅打开 PNG 文件选择框，或直接打开示例
cargo run --locked --release -p snaprust -- --open
cargo run --locked --release -p snaprust -- .\docs\images\editor.png
```

示例文件是一张 1120 × 700 的不透明 PNG。中文路径和带空格的文件名可以用双引号包起来。单文件模式在编辑器和最后一张贴图关闭后退出，托盘模式继续等待下一次操作。重新构建前请从托盘退出已启动的程序，避免 Windows 锁定可执行文件。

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

## 框选和截图

1. 将指针移到目标屏幕，按 Ctrl + 1 或从托盘开始区域截图。灰色单线十字贯穿当前显示器，左下角以纯文字显示快捷键，每个快捷键一行。拖选时提示保持可见，松开后切换为编辑快捷键。桌面保持实时，十字线和提示不会进入截图。按 Esc、单击右键或切换焦点可取消。
2. 拖出矩形后松开鼠标，或单击高亮的窗口范围。按 Ctrl + A 截取当前显示器。只收集已确认区域内的可见像素，窗口被遮挡时，结果包含遮挡内容。首次框选不能跨屏拼接。
3. 进入编辑器后可拖动选区和调整手柄。缩小选区复用已有底图，超出底图才隐藏编辑器并重新抓取目标区域。按 Ctrl + S 保存，按 Ctrl + C 复制，按 Esc 放弃编辑。
4. 普通截图使用 Windows GDI 单次复制。受保护的视频、部分硬件叠加内容或安全桌面可能无法正确显示。单边最多 16,384 像素，临时位图和冻结图像合计最多 256 MiB，另有界面和显存开销。

## 工具栏排序和标注编辑

在选区工具栏右键点要移动的图标，再点目标位置，或按左右方向键微调。回车或 Esc 结束排序。想还原时右键点图标，选「恢复默认」。顺序保存在 `%LOCALAPPDATA%\SnapRust\selection-toolbar.txt`，只记录图标名称。窄屏排序时两行一起显示，使用时始终能在首行找到贴图、复制、保存、文字和 OCR。

按 **V** 后拖动标注可移动它，拖空白处移动选区。点图形边线后拖蓝色圆点可调大小或箭头端点，白色方块始终调整选区。选中标注可改颜色和粗细，双击文字重新编辑。方向键移动 1 像素，Shift 加方向键移动 10 像素。Delete 或退格键删除当前标注，Esc 取消拖动或选中，Ctrl + Z 撤销，Ctrl + Shift + Z 重做。打开本地 PNG 也可以编辑本次新画的标注。

用 `cargo test --locked -p snaprust --features visual-test interaction_tests` 在 GPUI 测试窗口中验证排序、鼠标拖动、文字回调及撤销。该测试只用合成图。

## 手动滚动长截图

1. 用 **Ctrl + 1** 框选一个可滚动的正文区域。按 **L** 或点选区工具栏的上下双箭头「长截图」，窄屏默认从「…」展开。先拼接再标注，已有标注需先撤销或删除。单独打开的 PNG 不支持采集。
2. 编辑器暂时隐藏。将鼠标移入选区，缓慢向下滚动，尽量让前后画面重叠一半。观察控制条的高度变化。若无法对齐，往上回滚一点再试。不要移动窗口或改变缩放比例。
3. 停稳后点「完成」查看长图。控制条有焦点时可按回车完成。在控制条或原滚动文档按 Esc 可返回原选区，等待末帧时也可取消。文档须仍位于选区中心并处于前台。切到其他应用后，SnapRust 不接管它的 Esc。
4. 完成后按空格、L 或点长截图图标切换全览和细节，滚动查看各段。按 Ctrl + S 保存、Ctrl + C 复制或 P 贴图，输出保留原分辨率。

采集中会反复读取选区内可见的内容。请避开浮窗、固定侧栏和动画。选区至少 64 × 96 像素，成图单边最多 16,000 像素，RGBA 数据最多 64 MiB。若控制条与选区重叠且系统无法将它排除，请缩小范围，在选区外留出放置控制条的空间。约 60 秒没有新增内容时会自动停止。

### 长截图回归测试

拼接算法可离屏验证。以下命令只使用合成像素。

```powershell
cargo test --locked -p snaprust-core scroll::
```

在交互式 Windows 桌面上，可单独运行[实机脚本](../scripts/windows/test-scroll.ps1)。脚本会覆盖鼠标所在屏幕显示一份带行号的测试文档，驱动真实框选窗口和编辑器，覆盖从长截图命令直接启动以及从工具栏进入的两种路径，临时保存 PNG、逐像素比对后删除。测试期间请勿切屏、复制或遮挡文档。它使用临时快捷键配置和独立的界面进程，不注册全局热键，只核对剪贴板序号。运行前请确认允许采集该测试区域。

```powershell
.\scripts\check-windows.ps1
.\scripts\windows\test-scroll.ps1        # 常用场景
.\scripts\windows\test-scroll.ps1 -Full  # 包括容量上限和约 60 秒无新增内容的超时
```

`-Full` 会让测试文档和临时弹窗依次获得焦点，发送 Esc 按下和松开事件。请保持键盘和鼠标空闲。重复表格用例需要足够大的屏幕容纳 1764 × 1148 像素和控制条。用 `-Cases 'documentEsc,startEsc,finishEsc'` 可单独复测焦点和取消。

## 文字、贴图和识别

- 按 T 后点选输入位置，输入法负责组合和选词。回车确认，Shift + 回车换行，Esc 取消当前段落。输入时按保存快捷键（默认 Ctrl + S，可改为 F8 等）会先提交本段文字。普通字符、输入法组词和文本编辑常用按键优先用于输入。
- 编辑器或贴图另存时，文件名省略扩展名会自动补上 `.png`，已有同名 PNG 时会先询问是否覆盖。取消后可继续编辑。
- 按 P 把当前选区和标注直接贴到桌面。拖动可移动，滚轮缩放，Ctrl + 滚轮调透明度，双击或 Ctrl + 0 恢复显示。右键菜单可复制原图或另存 PNG。Esc 只关闭获得焦点的贴图。
- 再次截图时可以单击选中可见贴图，包括用新版程序单独打开 PNG 生成的贴图。也可以把贴图与其他窗口一起框选。截图按贴图当前的位置、大小、透明度和遮挡关系取像。框选期间按 Ctrl + Alt + H 隐藏或恢复托盘进程管理的贴图时，鼠标下的选区会随之更新。隐藏贴图和框选工具不会进入结果。
- 从托盘框选识别文字时，按 Esc 或点「取消」可以关闭等待窗口，迟到的识别结果会被丢弃。
- 按 O 在截图中拖选文字。定位时 Windows 在本机对选区运行 OCR，应用只取坐标。选好后只从高亮条带取文。Ctrl + C 复制所选文字，Ctrl + A 识别整块选区，Esc 返回编辑。右键托盘选择「OCR 识别文字」，框选后直接显示结果。识别优先用已安装的简体中文组件，其次为其他中文或英文组件。
- 按 I 复制指针所在像素的十六进制色值。按 Q 读取二维码，内容仅作文本展示。按 X 绘制实色遮盖框，与画笔、文字和形状共用同一套 12 色色板。按 V 选中遮盖框可重新选色。按 M 添加马赛克，按 Ctrl + Z 撤销。隐藏重要信息请用实色遮盖，导出前逐处检查。
- 右键托盘可直接选择「识别二维码」，也可统一隐藏、恢复或关闭贴图。

## Windows 快捷键设置

右键通知区域的 SnapRust 图标，选择「设置」。默认打开「工具栏顺序」。选中工具可上移、下移、置顶或置底，调整后自动保存。双击同一行就能录制该工具的编辑快捷键，与「截图编辑」页同步。「取消」可移动，按键固定为 Esc。「恢复本栏默认」只还原顺序。

「全局快捷键」可从其他应用直接启动操作，「截图编辑」的按键仅在编辑器内生效。「操作速查」列出固定按键和手势。单独打开 PNG 不注册全局键，切回窗口时会更新已保存的工具栏顺序与按键。

| 全局操作 | 默认启用 | 可选推荐键 |
|---|---|---|
| 自由截图 | Ctrl+1 | |
| 隐藏或恢复贴图 | Ctrl+Alt+H | |
| 全屏截图 | | Ctrl+Shift+1 |
| 截图贴图 | | Ctrl+Alt+P |
| 截图复制 | | Ctrl+Alt+C |
| 截图保存 | | Ctrl+Alt+S |
| OCR 识别文字 | | Ctrl+Alt+O |
| 长截图 | | Ctrl+Alt+L |
| 文字标注 | | Ctrl+Alt+T |
| 读取二维码 | | Ctrl+Alt+Q |
| 屏幕取色 | | Ctrl+Alt+I |

- **启用推荐键**　选中一项，点「使用推荐键」。点「补齐推荐键」只填充未设置的推荐项，跳过冲突并显示数量。原有绑定优先，手动清空的默认键在重启后仍保持关闭。
- **修改按键**　双击一行或点「录制按键」，按下新组合便会保存。Esc 取消录制，Delete 或退格键清除。也可手动输入后点「应用」，例如 Shift+Ctrl+X。全局字母或数字键需搭配 Ctrl 或 Alt，可再加 Shift。功能键支持 F1 至 F19，Windows 保留 F12。编辑键可用单个字母。
- **解决冲突**　改绑失败时保留原键。启动时注册失败的组合会标明「不可用」，释放占用后右键托盘重试，或在设置中更改。点「恢复此项」或「清除」立即保存，恢复本组默认前会确认。设置保存在 `%LOCALAPPDATA%\SnapRust\shortcuts.txt`。
- **直接启动**　截图贴图、复制、保存、OCR、长截图、文字标注和二维码都要先完成框选。屏幕取色等待确认颜色。
- **截图编辑**　17 项编辑键分为常用操作、标注工具、选区与编辑。普通截图后可按 L 开始长截图。操作速查页列出框选、文字、OCR、长图和贴图的固定操作。

### 快捷键回归测试

构建 Release 后在交互式桌面运行 `.\scripts\windows\test-shortcuts.ps1`。脚本使用临时配置，短暂注册测试组合与可用的推荐键，请保持键盘空闲。它检查录制、冲突、清除、推荐和重启恢复，向隔离托盘窗口投递热键消息，打开普通截图与长截图的框选窗口后直接取消。不会确认选区或读写剪贴板。实际拼接和导出由前面的长截图脚本验证。

## 实机验收清单

未经明确同意，不采集用户桌面或读写真实剪贴板。常规测试使用合成像素和独立内存设备上下文。

| 操作 | 预期结果 |
|---|---|
| 无参数启动，连续两次触发框选再分别按 Esc、右键取消 | 没有额外主窗口，取消后仍可继续，无文件和剪贴板写入 |
| 在获准区域反向拖选，调整手柄，再次触发快捷键 | 选区位置和尺寸正确，编辑器保留原会话，遮罩与工具栏不进入截图 |
| 在不同 DPI、负坐标外接屏上截图，断开屏幕或模拟读取失败 | 坐标与光标一致，失效时退出或恢复上次有效选区，可重新操作 |
| 框住带行号的文档，开始长截图，向下滚动数次，暂停后点完成 | 控制条和边框不进入结果。高度只随新内容增加，行号连续，固定页眉页脚各保留一次 |
| 开始长截图后取消，重新开始后大幅滚动并回滚重试 | 取消返回原图，不改剪贴板。无法对齐时不追加错误内容，恢复重叠后可继续 |
| 在长图中按空格切换预览，滚动到末段遮盖文字，导出 PNG | 预览比例不影响成图尺寸，末段标注位置正确。若 OCR 提示超过系统尺寸上限，缩小选区后重试 |
| 打开示例，调整选区，按 R、E、A、B、M、X | 分别可画矩形、椭圆、箭头、画笔、马赛克和实色遮盖。标注与光标对齐 |
| 按 Ctrl+Z、Ctrl+Shift+Z 或 Ctrl+Y | 每次撤销或恢复一条标注 |
| 按 Ctrl+S，先取消再另存到新的中文文件名 | 取消后保留编辑内容。另存成功后关闭窗口。导出像素尺寸等于选区尺寸，图片不含工具栏 |
| 在不同缩放比例的屏幕上测试狭长和宽幅图片 | 预览保持长宽比，选区手柄、取色点和导出位置一致 |
| 按 T 后用中文输入法选词、换行，点击保存或贴图 | 组合键由输入法处理，提交后的文字和导出位置一致 |
| 按 P 后缩放、调透明度、另存，再在多张贴图间切换焦点 | 另存保留原始像素，Esc 只关闭当前贴图 |
| 按 O 拖选后再全选，按 Q 识别二维码 | 选字框与原图对应，结果窗口初始无选中内容，取消不改剪贴板 |
| 从托盘选择 OCR 或二维码后取消，再更改快捷键 | 取消不读屏，未绑定快捷键也能从菜单启动，快捷键冲突保留原设置 |
| 按 Esc 或取消文件选择 | 退出预览，不写入文件或剪贴板 |
| 经允许后在隔离剪贴板中测试 Ctrl+C 和 I | 前者写入图片，后者写入十六进制色值。复制图片时，编码期间出现的新剪贴板内容应优先保留 |

文件预览只接受不含透明像素的 PNG。单边上限为 16,384 像素。解码缓冲与必要的 RGBA 转换缓冲合计预算为 256 MiB，进程和显存的总用量还包括预览纹理等资源。保存时需使用以 `.png` 结尾的文件名。复制图片时同时准备注册格式 `PNG` 和 `CF_DIB`。

## 单独验证保存耗时和窗口释放

[Windows 实测记录](windows-performance.md) 说明测试环境、测量起止点和未覆盖场景。

用合成 4K 图片单独测量移动已有标注的 CPU 耗时。每种布局预热 5 帧、采样 60 帧，末帧与完整合成逐像素比对并检查撤销。测试不会打开窗口、读取桌面或使用剪贴板。

```powershell
cargo test --locked --release -p snaprust --bin snaprust -- --ignored --exact ui::editor::preview::measure::drag_preview --nocapture --test-threads=1
```

保存耗时和窗口释放可分别验证。

```powershell
cargo test --locked --release -p snaprust-core --lib -- --ignored --exact output::measure::save_latency --nocapture --test-threads=1
cargo test --locked --release -p snaprust --bin snaprust -- --ignored --exact app::windows::tests::reopen_overlay_after_releasing_gpu --test-threads=1
```

第一条在系统临时目录对合成的 1080p、4K 图片各运行 3 轮预热和 20 轮正式测试，分别新建和覆盖 PNG。统计从标注合成到文件写入、同步和重命名完成的中位数和 P95，文件选择和界面响应时间另计。每次保存后在计时区间外读回并比对全部像素。第二条使用合成图短暂打开四次编辑器，验证图形设备释放、重新初始化，并从返回临时保存路径开始验证后台导出与自动关闭。第二次从文字标注入口验证输入和导出，第三次验证贴图接管焦点，第四次验证框选后直接贴图。测试不截取桌面。

## 专项检查和离线打包

原生窗口测试会短暂取得焦点。下面的测试分别启动进程，使用合成像素。内存剪贴板格式测试包含在常规检查里。隔离测试只在新建的非交互窗口站运行，若系统拒绝创建会直接失败，不回退到用户剪贴板。

```powershell
$tests = @(
    'platform::windows::pin::tests::native_pin_lifecycle',
    'platform::windows::pin::tests::cancel_pin_save',
    'platform::windows::dialogs::ocr_wait::tests::cancel_before_queued_result_and_retry',
    'platform::windows::recognition::tests::synthetic_ocr',
    'platform::windows::dialogs::tests::native_results',
    'platform::windows::text::tests::native_edit',
    'platform::windows::clipboard::isolated::private_station_round_trip'
)
foreach ($test in $tests) {
    cargo test --locked --release -p snaprust --bin snaprust -- --ignored --exact $test --nocapture --test-threads=1
}
```

以下两项实机测试默认跳过，须分别获得使用者明确授权。不要把授权变量写入配置文件，或批量运行全部忽略测试。

- [系统剪贴板](../src/platform/windows/clipboard/live.rs) 的 `platform::windows::clipboard::live::system_round_trip` 会覆盖当前剪贴板。先保留需要的内容并暂停其他复制操作。把获准覆盖时的 `GetClipboardSequenceNumber()` 十进制值传给单次测试进程的 `SNAPRUST_TEST_REPLACE_CLIPBOARD_VERSION`，用 `--ignored --exact` 指定这一项。版本变化即停止。结束时只清理仍由测试窗口持有的数据，无法恢复原内容。
  - 同时给该进程传入 `SNAPRUST_TEST_PASTE_APPS=1` 可选测[经典记事本和 WPS 文字](../scripts/windows/test-paste.ps1)。需要 PowerShell 7 和可用的 `KWPS.Application`。新建隐藏窗口和空白文档，通过临时 DOCX 检查内嵌图片。第三方应用粘贴与版本检查之间仍有时间差，测试结束前请暂停复制操作。测试不会打开已有用户文档。若第三方窗口被接手，测试会放弃自动关闭该文档。
- [真实文档](../src/app/windows/live.rs) 的 `app::windows::live::measure_live` 每次都会采集整屏，随后按中央选区或整屏处理。使用无敏感内容的全屏文档，关闭通知和浮窗，把该窗口十进制句柄传给单次测试进程的 `SNAPRUST_LIVE_DOCUMENT_HWND`，用 `--ignored --exact` 指定这一项。前台、尺寸与九点窗口检查不能排除所有遮挡。选区 PNG 在临时目录中写入和读回，核对后删除。测试不复制图片或文字。
  - 每轮关闭窗口后检查截图纹理和贴图像素的强引用，以及 GPUI 图形模式。最后一轮结束后留出 20 秒，可按测试进程 ID 采样工作集与专用提交量，参考[实测记录](windows-performance.md#关闭窗口后的内存)。

贴图复截验证需单独获准采集全屏。测试程序会先用测试图覆盖显示器，打开多张贴图，反向框选、点选并截取全屏，逐像素检查后再保存到临时目录并回读。测试期间请勿切换窗口或遮挡屏幕。

```powershell
$env:SNAPRUST_TEST_PIN_RECAPTURE = 'fullscreen'
try {
    cargo test --locked --release -p snaprust --bin snaprust -- --ignored --exact platform::windows::picker::windows::tests::native_pin_recapture --nocapture --test-threads=1
} finally {
    Remove-Item Env:\SNAPRUST_TEST_PIN_RECAPTURE
}
```

豆包和微软拼音验证可使用真实按键。按需选择已安装的输入法用例。在验证窗口和第二个编辑器中输入 `nihao`，空格选「你好」，再回车。两项均核对提交内容，编辑器还会逐像素回读临时 PNG。

```powershell
$env:SNAPRUST_MANUAL_IME = '1'
try {
    cargo test --locked --release -p snaprust --bin snaprust -- --ignored --exact platform::windows::text::tests::doubao_ime --nocapture --test-threads=1
    cargo test --locked --release -p snaprust --bin snaprust -- --ignored --exact platform::windows::text::tests::microsoft_pinyin --nocapture --test-threads=1
    cargo test --locked --release -p snaprust --bin snaprust -- --ignored --exact app::windows::tests::reopen_overlay_after_releasing_gpu --nocapture --test-threads=1
} finally {
    Remove-Item Env:\SNAPRUST_MANUAL_IME
}
```

### 生成发布包

在 x64 Developer PowerShell 中准备 WiX 3.14.1 的工具目录。可将 [WiX NuGet 包](https://www.nuget.org/packages/WiX/3.14.1) 解压到本地，使用其中含 `candle.exe`、`light.exe` 的 `tools` 目录。EXE 启动器由 Windows 自带的 .NET Framework 4.x C# 编译器构建。以下命令在仓库根目录运行。

```powershell
$wix = 'C:\tools\wix\tools'
.\scripts\check-windows.ps1
.\scripts\windows\release.ps1 -WixBin $wix
$out = (cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json).target_directory
$exe = Join-Path $out 'x86_64-pc-windows-msvc\windows-size\snaprust.exe'
.\scripts\windows\test-installers.ps1 -WixBin $wix -Executable $exe
.\scripts\windows\test-package.ps1 -Executable $exe
```

Windows 发布脚本使用 Cargo 的 `windows-size` 配置，开启跨依赖链接优化。应用、共享核心、PNG 编解码和图形绘制保留速度优化，其余第三方依赖优先减小体积。保留异常展开，使 OCR、贴图导出和窗口回调仍能处理异常。常规 `--release` 和 macOS 打包不使用这套配置。

发布脚本从本次 Cargo 输出读取实际生成的主程序路径，支持自定义 `CARGO_TARGET_DIR`。验收时，快捷键和长截图脚本也传入上面的 `-Executable $exe`，避免测到常规构建。运行前先按各自说明准备测试窗口和授权。

在交互式桌面上依次运行以下两项。保存测试使用临时快捷键和合成 PNG，检查文字输入时保存、覆盖确认、取消和重试。贴图测试需先获准采集测试窗口区域，测试期间保持桌面无遮挡、鼠标和键盘空闲。两项都不读写系统剪贴板。

```powershell
.\scripts\windows\test-save.ps1 -Executable $exe
.\scripts\windows\test-pin.ps1 -Executable $exe
```

发布脚本读取应用版本，嵌入图标与文件版本，静态链接 MSVC 运行库，并映射源码路径。三个文件都输出到 `dist`。同一版本的 Setup.exe、MSI、Portable.zip 和 macOS DMG 放在同一个 GitHub Release 中。若两端的构建提交不同，在发布说明中分别标明源码链接。保留仓库对 `dist` 和 `target` 的忽略规则。正式安装包仅面向当前用户，并允许同版本覆盖更新，分别对应 WiX 的 ICE91 和 ICE61 提示。

安装测试会生成独立的产品编号和升级编号，在临时目录安装和卸载测试产品，验证升级、同版本覆盖更新、阻止降级、文件哈希、快捷方式以及额外文件保留。只需便携包时，可运行 `.\scripts\package-windows.ps1 -Portable -Executable $exe`。不传 `-Portable` 仍可生成包含旧版安装脚本的开发用 ZIP。

[源码导读](architecture.md) 汇总调用关系。[实测记录](windows-performance.md) 列出了测试环境、性能数据及仍需复核的场景。

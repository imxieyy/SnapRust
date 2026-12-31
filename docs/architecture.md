# SnapRust 源码导读

SnapRust 在同一个 Cargo 工作区维护两个包。[snaprust-core](../crates/snaprust-core/src/lib.rs) 提供图像和编辑规则，不依赖 GPUI，也不需要屏幕录制权限。[snaprust](../src/main.rs) 负责桌面应用。macOS 从菜单栏启动，Windows 通过托盘或单独的 PNG 文件入口启动。两端通过 [open_editor](../src/app.rs) 创建同一个 GPUI 编辑器。

## 从入口找到实现

| 关注点 | 入口 | 负责的工作 |
|---|---|---|
| 编译目标 | [Cargo.toml](../Cargo.toml)、[build.rs](../build.rs) | 按目标选择依赖，仅 macOS 编译 `native/macos` 下的 Objective-C 并链接系统框架 |
| 平台接口 | [platform.rs](../src/platform.rs) | 按目标导出后端，定义编辑器能调用的服务及其参数 |
| macOS 桌面 | [macos/mod.rs](../src/platform/macos/mod.rs) → [resident.rs](../src/platform/macos/session/resident.rs) → [app/desktop.rs](../src/app/desktop.rs) | 菜单栏、全局快捷键、捕获会话和多屏变化 |
| Windows 桌面 | [windows/mod.rs](../src/platform/windows/mod.rs) → [session.rs](../src/platform/windows/session.rs) → [app/windows.rs](../src/app/windows.rs) | 托盘生命周期、按需启动的界面进程、单屏截图、对话框和导出回复 |
| Windows 文件预览 | [app/file.rs](../src/app/file.rs) | 选取 PNG、后台解码、设置窗口尺寸 |
| 共享交互 | [Editor](../src/ui/editor.rs)、[工具栏](../src/ui/editor/view/toolbar.rs)、[键盘](../src/ui/editor/keyboard.rs) | 维护本次编辑状态、显示预览、派发动作 |
| 长截图 | [会话控制](../src/ui/editor/scroll.rs)、[平台回调](../src/platform/scroll.rs)、[拼接核心](../crates/snaprust-core/src/scroll.rs) | 固定选区采样、重叠校验、原图拼接、全览和细节切换 |
| 共享核心 | [crates/snaprust-core](../crates/snaprust-core/src/lib.rs) | 选区几何、像素读写、标注合成、撤销、选字与 PNG 输入输出 |

[main.rs](../src/main.rs) 只调用 `platform::run()`。构建脚本读取 Cargo 提供的目标系统，因此在 Mac 上检查 Windows 目标时也会跳过 macOS 原生代码。平台相关的窗口句柄、系统 API 和回调约定留在各自的后端。

两端共用 [ScreenRequest 和截图窗口配置](../src/app.rs)。请求状态分为空闲、等待截图和独立 OCR。完成或取消截图只消耗等待中的截图请求，独立 OCR 的回复还要匹配会话编号。macOS 在独立 OCR 面板关闭前保留请求，Windows 允许新截图取代正在识别的请求。截图窗口先隐藏创建，macOS 交给 AppKit 定位，Windows 将显示器原点按 DPI 换成逻辑坐标，可保留负坐标。

## macOS 上的一次截图

1. [macOS 入口](../src/platform/macos/mod.rs) 区分菜单栏、界面、独立识别进程和诊断模式。[菜单栏进程](../src/platform/macos/session/resident.rs) 独占状态栏、全局快捷键和设置。[界面进程](../src/app/desktop.rs) 处理浮动工具栏、编辑器和贴图。只有「打开 SnapRust」命令会主动显示[浮动工具栏](../src/ui/home/launcher.rs)。
2. 按 Control + 1 时，[原生快捷键](../native/macos/desktop/Shortcuts.m) 通过 [Desktop.m](../native/macos/Desktop.m) 调用 `sr_command`，Rust 将它转换为 `Command::Capture(StartMode::Select)`。点击浮动条的取景框也发送同一个命令。状态栏的「全屏截图」复用 `StartMode::Full`，直接截取鼠标所在的显示器并全选画面。其后的两个识别入口复用 OCR 和二维码命令，菜单显示当前生效的快捷键。
3. 没有界面进程时，菜单栏进程直接显示透明框选层。用户仍在框选时，约 80 ms 后开始准备界面进程。按 Esc 取消时会停止准备或释放新进程。只有确认有效区域并检查权限后才发送显示器编号和两个逻辑矩形。界面进程复查显示器和已有授权后截取该区域。当界面进程已经存在时，`SnapRust::handle_command` 在已有编辑器时优先激活它。[StartMode::capture_request](../crates/snaprust-core/src/actions.rs) 供两端共用。只有整屏截图和取色使用 `FullDisplay`，其余入口先实时框选。macOS 独立 OCR 使用专用框选回调。自由框选和独立 OCR 共用[透明选区层](../native/macos/OCRSelection.m)。面板显示前读取指针位置，用两个灰色图层分别绘制横线和竖线。框选视图内的系统光标透明，避免在交点重复绘制。同一窗口内移动时只需移动十字线视图，确认前不申请权限、不读取屏幕像素。取消时清空待处理请求。独立 OCR 的 `StandaloneOcr` 还会跟踪结果面板，直到关闭或失败。
4. [Capture.m](../native/macos/Capture.m) 把确认的矩形换算为 ScreenCaptureKit 的 `sourceRect`，只截取对应像素，保留可见贴图并排除其余自身窗口。[sr_captured](../src/platform/macos/callbacks.rs) 记录底图左上角和整个显示器的像素尺寸，优先创建共享底图。即使权限被拒绝，`finish_capture` 也会清空请求。
5. `finish_capture` 把图像、窗口参数、会话编号和启动模式交给 [open_editor](../src/app.rs)，再由原生层把窗口放到目标显示器。`StartMode::editor_launch` 把已确认区域交给编辑器，保留原点。直接贴图、复制、保存、文字、扫码和长截图等操作等到 AppKit 在目标显示器上显示窗口，再由 `Presented` 回调触发一次。旧会话和重复回调不会启动动作。取消保存或输出失败后保留普通编辑状态。只有在 [pointer.rs](../src/ui/editor/pointer.rs) 确认的新范围超出已有像素时才进入 `Recapturing`。回调匹配会话、屏幕、尺寸和选区后更新底图，失败时恢复上次有效选区。
6. 点击图钉或按 P，`Action::Pin` 调用 [pin_selection](../src/ui/editor/effects.rs)。`selection_or_target` 优先返回已确定的选区，否则取指针下的窗口，找不到窗口时使用已捕获图像的边界。贴图位置和[像素合成](../crates/snaprust-core/src/paint.rs) 共用这一次选区计算。[PinController.m](../native/macos/desktop/PinController.m) 创建贴图成功后，编辑器才关闭。

### 菜单栏与界面进程

[会话管道](../src/platform/macos/session/pipe.rs) 只传命令、矩形、快捷键快照、贴图状态和回执。界面进程启动前校验父进程的可执行文件路径和两根匿名管道。帧长上限为 4096 字节。菜单栏进程只在主线程读取快捷键状态，按序发送到界面进程。贴图和来源窗口留在同一界面进程，焦点交接不跨进程。

[显示器变化处理](../src/ui/editor/display.rs) 保留当前窗口，把冻结区域转换为本地图像。选区、待确认文字、标注及两个历史栈一起转到冻结图的局部坐标。原显示器编号清零，GPUI 通过等比视口绘图，AppKit 负责在主屏重新定位。迟到的重抓回调不会替换图像。长截图单独区分显示器中断与主动取消，前者停止取帧并交付已经拼好的行。

再次框选时，主线程收起贴图的悬停按钮，按 `SRPinView` 收集可见窗口编号。取图前重新获取编号快照，供后台设置 ScreenCaptureKit 过滤器。若系统列出了界面进程，就排除该进程并将贴图列为例外。若系统未列出该进程，就逐个排除非贴图窗口。菜单栏进程的窗口始终排除。

所有 GPUI 窗口已关闭且没有捕获请求、导出任务或贴图时，界面进程设置一次性 4 秒定时器。旧定时器不能关闭新会话。菜单栏进程只接受当前进程对应的空闲通知，且已处理的消息数必须等于已发送的消息数。回收时关闭输入管道，后台线程等子进程退出，不轮询空闲状态。

隐藏贴图、独立保存面板及仍在进行的读写会阻止空闲退出。若主进程意外断连且仍有窗口或贴图，界面进程提供临时菜单，避免自动展示已隐藏的内容。

### 为什么 Pin 后要等源窗口关闭

GPUI 的 `remove_window` 会安排稍后关闭原生窗口。如果在 Pin 的同步调用中抢先设置焦点，旧窗口关闭时可能把焦点还给其他应用。贴图控制器监听本次编辑器的关闭通知，在下一轮主队列中检查贴图仍然可见且没有更新的操作，然后交接键盘焦点。

截图面板可以接收按键，但部分中文输入法需要宿主应用处于前台。选中 T 时，[AnnotationFocus.m](../native/macos/AnnotationFocus.m) 记住原应用并提前激活 SnapRust，点选输入位置时再检查一次。普通关闭会把焦点交还原应用。若直接贴图，恢复焦点的时机推迟到贴图关闭，以免打断贴图接收 Esc。用户已切换应用时不抢回焦点。

[PinView.m](../native/macos/desktop/PinView.m) 仅在当前贴图聚焦时处理 Esc、⌘C、⌘S 和 ⌘0。隐藏、关闭、切换贴图时取消过期的焦点请求，不注册全局 Esc。贴图原图由面板独立持有。控制器按由后到前的顺序恢复贴图。有可见贴图时，显隐操作只隐藏。贴图另存时先记录目标文件身份，编码后在同目录暂存，新增文件用排他重命名，已确认替换的文件在提交前再次核对身份和变更时间。

## Windows 上的一次截图

1. [托盘](../src/platform/windows/tray.rs) 使用隐藏的顶层窗口接收热键与菜单事件。无参数启动时，常驻进程使用 GPUI 的无图形模式，负责热键、通知图标和设置。首次操作按需从同一可执行文件启动界面进程。两个进程通过继承的匿名管道传递命令、快捷键和状态，截图像素与识别结果保留在界面进程。单独打开 PNG 沿用单进程路径。
   界面进程在编辑器关闭后释放图形设备。无窗口、待处理截图、托盘 OCR 或贴图时启动一次性 4 秒计时。托盘仅在全部命令均获确认时接受空闲通知，关闭管道以结束该会话。若托盘意外断连而界面仍有工作，界面进程临时接管托盘，保护正在编辑的内容和隐藏贴图。
2. [单屏选择层](../src/platform/windows/picker.rs) 只使用窗口矩形、指针和显示器信息绘制实时遮罩。[十字线](../src/platform/windows/picker/crosshair.rs)随指针更新，选区没变时只还原并重画辅助线覆盖的遮罩像素。确认时先销毁选择窗口，再通知 [桌面事件循环](../src/app/windows.rs)。取消会结束等待，不触发像素读取。
3. [屏幕请求](../src/platform/windows/screen.rs) 保留原生显示器标识、虚拟桌面原点、物理尺寸和 DPI。后台等待桌面合成后再次校验目标，用 [GDI](../src/platform/windows/pixels.rs) 单次复制已确认区域，生成带显示器内偏移的 BGRA 底图。成功后用 `StartMode::Full` 选中这份底图。透明[编辑窗口](../src/platform/windows/overlay.rs) 客户区覆盖目标显示器，导出只使用底图和标注。
4. 重新截取前必须匹配当前编辑会话和原显示器，再隐藏编辑器并读取目标区域。完成后恢复窗口，按会话编号投递 `EditorReply::Recaptured`。读取失败恢复上次有效选区，显示器失效时关闭编辑器。

## Windows 上的文件编辑预览

[文件入口](../src/app/file.rs) 接收命令行传入的文件路径。传入 `--open` 或点击托盘中的「打开 PNG」会打开文件选择对话框。[open_png](../crates/snaprust-core/src/input.rs) 在后台解码，并拒绝包含透明像素的图像。

文件入口把 PNG 原始尺寸写入 `Capture::screen_pixels`，把显示窗口的逻辑尺寸写入 `points`，用 `StartMode::Full` 选中整张图。预览按窗口尺寸缩放，导出保留源图分辨率。矩形、椭圆、箭头、画笔、马赛克、实色遮盖以及撤销和重做都走共享编辑器。保存时通过 [Windows 对话框](../src/platform/windows/mod.rs) 选择以 `.png` 结尾的路径，复制时由 [clipboard.rs](../src/platform/windows/clipboard.rs) 向系统剪贴板写入 PNG 或 Unicode 文本。

单独打开文件时不会注册全局按键或抓取桌面。关闭编辑器后释放图形设备，若创建了贴图则保留进程至最后一张贴图关闭。详见 [Windows 开发与验收](windows.md)。

## Windows 编辑与输出

- [文字输入](../src/platform/windows/text.rs) 在编辑器所属线程中创建原生 EDIT，组合期间回车和 Esc 交给输入法。提交后由[字形渲染](../src/platform/windows/text/render.rs)提供标注局部边界和最终像素。
- [识别工作线程](../src/platform/windows/recognition.rs) 在底图或已合成图片上提取灰度选区。Windows OCR 定位文字时调用本机识别引擎，应用只取单词框。拖选后识别选中的条带，全选和托盘独立 OCR 可进入[结果对话框](../src/platform/windows/dialogs.rs)。二维码在本地解码，链接不会自动打开。
- [贴图窗口](../src/platform/windows/pin.rs) 独立持有合成图。Win32 按原始 RGBA 通道掩码绘制。编辑器关闭时在同一 UI 线程核对前台窗口，只有原编辑器仍持有前台时才把焦点交给目标贴图。缩放、透明度和位置只影响显示。异步保存和复制按请求编号返回。
- [剪贴板](../src/platform/windows/clipboard.rs) 在工作线程编码 PNG 并准备 DIB。主线程以仍存活的源窗口为所有者，打开后核对版本再发布。不从剪贴板导入图片。
- [快捷键设置](../src/platform/windows/settings.rs) 分开保存 11 项全局操作和 17 项编辑绑定。[全局键定义](../src/platform/windows/settings/globals.rs) 使用稳定的配置名，优先保留旧绑定。[托盘热键](../src/platform/windows/hotkeys.rs) 在所属线程调用 RegisterHotKey，先注册新组合，成功后才释放旧键。设置窗口录制时接收已经注册的组合，不触发对应功能。主进程通过私有管道传递启动命令及快捷键快照，界面进程校验后再替换绑定，普通截图和直接操作共用实时框选与编辑器。

## 编辑器如何决定执行哪个动作

| 概念 | 生效时机 | 例子 |
|---|---|---|
| [Command](../src/events.rs) | 当前 macOS 桌面的应用级操作 | 识别文字和二维码、请求截图、退出 |
| [StartMode](../crates/snaprust-core/src/actions.rs) | 启动编辑器或首次框选时 | `AnnotateText` 在选区确认后选中文字标注工具 |
| [Action](../crates/snaprust-core/src/actions.rs) | 编辑器中的一次操作 | 选择工具、撤销、保存或贴图 |

[键盘](../src/ui/editor/keyboard.rs) 和 [工具栏](../src/ui/editor/view/toolbar.rs) 共用 [Editor::action](../src/ui/editor/actions.rs)。当按键和按钮表现不一致时，按以下顺序查看。

1. `platform::SERVICES.supports(action)` 检查当前后端是否提供对应服务。工具栏和键盘共用该判断。
2. `handle_reader_action` 先处理 OCR 选字。复制只取选中的文字，Esc 或再次点击 OCR 会退出选字。切换到其他工具时，先退出选字再继续执行。
3. `prepare_edit` 检查编辑器能否执行新动作。输入文字时，先让原生输入框提交草稿，等 `finish_text` 回调后再执行原动作。关闭操作跳过这一步。
4. `action` 执行工具切换、撤销、贴图、保存或识别。输入文字时先将撤销和重做交给原生输入框，颜色和字号同时更新文字草稿与原生输入框。取色和放大镜优先读取已合成的预览像素，未覆盖处读取冻结底图。首次框选的动作由 `StartMode::take_selection` 取出，取消保存或识别失败后不会再次自动触发。

### 按键与图标

[编辑器按键表](../src/ui/editor/bindings.rs) 保存动作和稳定标识。[keys.rs](../src/platform/keys.rs) 定义默认组合、保留键和键帽显示规则。复制、保存、撤销分别使用 macOS 的 ⌘C、⌘S、⌘Z 和 Windows 的 Ctrl+C、Ctrl+S、Ctrl+Z。macOS 的全局截图组合仍是 Control + 1。

编辑器按键表的 `sections()` 只决定显示分组，进程快照保持原有命令顺序。加载时优先保留显式配置，包括清空的按键。新默认键被占用时暂时不分配，释放占用后立即重新检查。收到快照时，已打开的编辑器刷新提示。

macOS 的[快捷键设置](../native/macos/desktop/ShortcutSettings.m) 只在录制时接收按键。[列表与速查](../native/macos/desktop/ShortcutList.m) 通过[原生桥接](../src/platform/macos/shortcuts.rs) 取得编辑器分组、原始命令编号和工具栏 SVG。AppKit 在下一次桥接调用前复制字符串。全局按键与编辑器按键按 ctrl、alt、shift、cmd 的顺序序列化。[Shortcuts.m](../native/macos/desktop/Shortcuts.m) 区分自动默认键、备用键和用户手动启用的推荐键。修改绑定时先取得新注册，再释放旧组合。批量启用会逐项校验并跳过冲突，最后统一同步快照。

浮动工具栏、选区工具栏和放大镜提示共用 [Icon](../src/ui/icons.rs)。图标在编译时嵌入，采用同一套 24 × 24 坐标、圆角描边和比例。GPUI 按显示尺寸缓存 SVG 遮罩，再按按钮状态着色。两端共用[选区工具栏](../src/ui/editor/view/toolbar.rs)的排列和操作。

[选区工具定义](../src/ui/toolbar/selection.rs) 集中维护按钮的动作、名称和图标。[编辑快捷键](../src/ui/editor/bindings.rs) 引用按钮定义，并保留既有命令编号。[设置页](../src/ui/toolbar/settings.rs) 将当前行映射到命令编号，排序前检查该行是否仍指向同一操作。Windows 的列表项和 macOS 的行快照保存这个编号，录制按键时用它定位操作。

设置和右键操作共用[排序逻辑](../src/ui/toolbar.rs)。[顺序文件](../src/ui/toolbar/preferences.rs) 只保存图标标识，读取时忽略已移除或重复的标识，补齐新按钮。两端工具栏和 Windows 快捷键配置共用[本地文件读写](../src/platform/preferences.rs)，限制文件大小并在完整写入后替换。窄屏排序时展示完整顺序，退出后为直接入口留出首行位置。macOS 浮动工具栏的提示区域随按钮一起重排。

macOS 的[焦点交接](../native/macos/CaptureFocus.h)只观察当前窗口在切换后的首次失焦。前台应用已变化、其他控件窗口持有焦点或用户正在按鼠标时不抢焦点。长截图期间，页面接收鼠标滚动，控制条在新的拼接高度确认后核对指针下的目标窗口。Esc 只由当前窗口处理。独立 OCR 复用框选窗口显示等待提示，处理结果前检查是否已取消。

编辑器窗口和原生对话框共用会话编号。识别、重抓或剪贴板编码被取消时，编辑器更新后台任务编号，拒绝旧任务的结果。后台编码可自然结束，取消后的图片不会发布到剪贴板。已确认的文件保存保持原有原子写入流程。

## 手动滚动长截图

1. 两端用 `Action::Scroll` 从已确认的桌面选区启动。macOS 浮动条和全局键还可用 `StartMode::Scroll` 先框选，编辑器可见后再启动。已有标注时要求先撤销，避免固定页脚移动后遮盖位置错误。
2. [编辑器任务](../src/ui/editor/scroll.rs) 保留原图，取当前选区作为首帧。原生控制条暂时接管交互，页面由用户滚动。[Session](../src/platform/scroll.rs) 为每次操作分配独立编号与消息通道，一次只等待一帧。任务释放时撤销通道并清理控制条，迟到的帧不能进入下次截图。
3. macOS 的 [ScrollCapture.m](../native/macos/ScrollCapture.m) 隐藏编辑器，显示可穿透鼠标的边框和独立工具条。[Capture.m](../native/macos/Capture.m) 用 `ScrollRegion` 复查会话和显示器，通过 ScreenCaptureKit 读取已确认的像素矩形。在 macOS 上，选区高不超过 1024 像素且面积不超过 2,097,152 像素时，[ScrollFrames.m](../native/macos/ScrollFrames.m) 用 `SCStream` 接收同一个选区的画面，每秒至多 30 帧。每次请求只回复一帧或一次空闲通知。拼接期间只暂存最新一帧，结束、取消和达到上限时停止采样。较大区域和连续采样失败时使用单帧截取。边缘位于非整数逻辑点的选区使用像素缓冲区取单帧，保证首尾帧与滚动帧坐标一致。Windows 的 [控制条](../src/platform/windows/scroll.rs) 隐藏编辑器并检查捕获排除状态，[工作线程](../src/platform/windows/scroll/region.rs) 等待桌面合成后用 GDI 读取同一区域。
4. [Stitcher](../crates/snaprust-core/src/scroll.rs) 每行抽样至多 128 列，跳过两侧窄边。精确和分桶后的颜色分别参与位移投票，再用原始采样值复核重叠，允许文字边缘有少量色差。静止行不参与移动区域的一致性检查。只接受唯一、向下且有足够细节的位移。表格边缘偶然重合的短条带如果没有唯一匹配行，仅用于检查整页是否周期性重复，避免误判反向滚动。短选区内的唯一匹配行过于集中时，只有重叠区域逐像素一致、没有静止的独特内容，并且匹配行跨度足够或画面大范围移动，才允许拼接。沿匹配行保留旧图上段并拼入新图下段，使固定页脚只保留在末尾。颜色分桶不改变成图像素。
5. `Added` 返回新增行数。`Unchanged` 和 `NoMatch` 保留上次成功结果，允许回滚重试。`Limit` 停止追加。初始区域至少 64 × 96 像素，成图单边不超过 16,000 像素，RGBA 数据最多 64 MiB。这个上限只计算成图像素，采样帧、原图和显存另计。
6. 取消恢复原图。未达上限时，点击完成会再取一帧。约 60 秒无新增内容会自动结束。拼接成功后清除旧标注栈、窗口矩形和 OCR 缓存，以长图左上角为原点全选结果。[Review](../src/ui/editor/view.rs) 控制等比全览和可滚动的细节视图。空格和长截图按钮都能切换预览。裁剪、标注及导出始终使用原图坐标。

## 图像、坐标与撤销

| 数据 | 单位及原点 | 对应源码 |
|---|---|---|
| macOS 屏幕和窗口 | 按显示器 ID 区分，AppKit 使用左下角原点 | [Capture.m](../native/macos/Capture.m)、[Desktop.m](../native/macos/Desktop.m) |
| 底图、选区与标注 | 显示器或源文件左上角起算的原图像素 | [capture.rs](../src/capture.rs)、[selection.rs](../crates/snaprust-core/src/selection.rs) |
| 工具栏、遮罩和手柄 | GPUI 窗口内的逻辑点 | [view.rs](../src/ui/editor/view.rs) |
| Vision 返回框 | 原始值是左下原点的归一化坐标，回调传回选区内的像素矩形 | [Vision.m](../native/macos/Vision.m)、[effects.rs](../src/ui/editor/effects.rs) |

`Rect` 的四个量按左、上、宽、高排列，右边界和下边界不包含在矩形中。两轴各自计算缩放比。例如 200 × 120 像素的图像占 100 × 60 逻辑点，选区 [50, 20, 60, 80] 的贴图位置与尺寸就是 [25, 10, 30, 40]。转换成 AppKit 坐标时还需要考虑显示器原点和 Y 轴方向。

[Annotations](../crates/snaprust-core/src/annotations.rs) 按绘制顺序保存标注，以一次提交为单位撤销和重做。实色遮盖和画笔、文字、形状共用同一套 12 色色板。当前编辑器单独记录遮盖填充色，与画笔颜色互不影响。修改已有遮盖框时只替换该标注的 RGB，合成始终写入不透明像素。导出始终从原图合成，不包含工具栏、选区边框、缩放和面板透明度。[桌面合成入口](../src/paint.rs) 把平台的文字绘制函数传给[核心绘制逻辑](../crates/snaprust-core/src/paint.rs)，核心无需依赖系统字体接口。

[标注编辑](../src/ui/editor/objects.rs) 从最上层开始命中测试，空心形状只响应边线。蓝色调整点和白色选区手柄优先于标注本身。[MarkDrag](../crates/snaprust-core/src/annotations/geometry.rs) 根据按下时的原图坐标更新同一层，松开后记录一次替换，取消时恢复原值。重新输入文字时仅在预览中隐藏原文，确认后原位替换。修改、删除和撤销都会使合成预览与 OCR 缓存失效。

[Capture](../src/capture.rs) 记录原图尺寸和显示尺寸。[FrozenFrame](../src/frame.rs) 管理底图的所有权，内部的 [BgraFrame](../crates/snaprust-core/src/frame.rs) 只需只读的 BGRA 字节、宽高、行跨度和原点。行跨度包含行末填充。区域截图保留它在显示器上的原点，读像素或提交裁剪时才减去该偏移，贴图定位只换算单位。

macOS 真实截图优先使用 [IOSurface](../src/platform/macos/surface.rs)，由 [Bridge.m](../native/macos/Bridge.m) 在 GPUI 交互层下方按原位置显示。合成器、取色器和 Vision 共用这份只读底图。更新选区或关闭窗口时移除旧底图，最后一个读者释放原生引用和读锁。创建或挂载失败时改用紧密排列的 GPUI 纹理。练习图和 Windows 文件预览都使用纹理。

[编辑器](../src/ui/editor/view.rs) 通过 GPUI 的 `canvas` 和 `Window::paint_image` 绘制已解码的单帧底图和标注分区，沿用相同的显示边界和缩放。上传纹理失败时，隐藏底图并暂停导出。单击可重试，已提交的标注会保留。

[Preview](../src/ui/editor/preview.rs) 在原图与设备像素对齐时，按[标注范围分区](../src/ui/editor/preview/regions.rs)。相交矩形反复合并，组内按原图层顺序绘制，马赛克始终能读到之前的标注。超过 32 个分区时合并成一个局部区域。上一帧的底图、选区、布局与分区中的有序标注内容一致时，复用文字测量和纹理。切换底图、重裁、修改标注时释放受影响的纹理。

macOS 的 [Text.m](../native/macos/Text.m) 为文字测量和导出使用同一套 Core Text 排版。预览把各行字形的实际边界向外扩展两个原图像素，覆盖抗锯齿边缘，再裁到选区。普通截图的像素未对齐时用一张完整选区纹理，只有标注覆盖的区域需要转换 BGRA 和 RGBA。长图在两种缩放模式下都只上传标注范围，避免拖动时反复重绘整张长图。

## macOS 的文字标注与识别

- **文字标注**由 [text.rs](../src/ui/editor/text.rs) 保存原图锚点和待执行的工具栏动作。[InlineText.m](../native/macos/InlineText.m) 在同一个窗口嵌入原生文本视图，处理输入法与换行。确认后作为一条标注参与撤销、预览和导出。取消或空白输入不会修改图像。
- **桌面 OCR** 通过 [OCRSelection.m](../native/macos/OCRSelection.m) 框选，确认后只抓取选区，不创建全屏冻结图或 GPUI 编辑器。
- **截图内 OCR** 由 [reader.rs](../src/ui/editor/reader.rs) 管理。Vision 只检测文字位置，[reading.rs](../crates/snaprust-core/src/reading.rs) 按行排列字块。松开鼠标后，只把选中的文字条带放在中性底色上交给 OCR。已标注时复用同一份合成结果，避免重新计算马赛克网格。⌘A 单独触发整个选区的识别。
- [Dialogs.m](../native/macos/Dialogs.m) 使用无动画面板展示完整结果。关闭时释放文本。只将用户选中的子串返回 Rust，校验会话后写入剪贴板。

[图像所有权](../src/platform/macos/pixels.rs) 通过 Core Graphics 数据提供者桥接。定位文字时，无标注的选区取自冻结图，有标注的选区先合成为 RGBA。贴图和编辑器各自持有引用，最后一个使用者释放提供者时，回调会归还对应的 Rust 引用。

macOS 普通截图和长图的[贴图路径](../src/ui/editor/effects.rs)按选区和标注选择像素来源。选区恰好等于整份底图且没有标注时，直接引用原始 BGRA 数据和实际行跨度。裁剪或添加图形标注后，仅复制选区内的像素，在独立的 BGRA 副本上合成。存在文字标注时使用原有 RGBA 合成器，保留系统文字和彩色字形的显示效果。三条路径均使用同一选区换算位置。

[VisionBuffer.h](../native/macos/VisionBuffer.h) 统一管理文字定位和识别所用的 BGRA 像素缓冲。界面进程在 Vision 队列上把选区按原分辨率画入缓冲区，减少定位期间的临时内存。缓冲区准备失败时，仍可用原来的 CGImage 定位。

[大缓冲区分配](../src/platform/macos/buffers.rs) 仅用于 macOS 进程中对齐为 1、大小至少为 4 MiB 的字节缓冲区。新建时要求清零的缓冲区使用匿名映射，释放时直接归还给系统。普通分配与后续扩容使用系统分配器，避免 PNG 编码反复复制大块内存。两种分配均在可用范围外预留一个字节区分释放方式。

[OCR 缓存](../crates/snaprust-core/src/ocr.rs) 存放最近一次完整选区识别的文字。[选字模式](../src/ui/editor/reader.rs) 拖动时复用高亮矩形的缓冲区。按 ⌘A 或 Ctrl+A 识别整块选区时，如果选区和标注未变，可直接沿用定位文字时生成的合成图。选区或标注一旦变化，`invalidate_selection` 会退出选字模式，同时让预览和文字结果失效。迟到的拖选回复无法触发复制。

[VisionWorker.m](../native/macos/VisionWorker.m) 按需启动同一可执行文件的本地识别进程。父子进程核对可执行文件路径，子进程还检查标准输入、输出是否为管道。选区像素和返回文本只经管道传递。父进程在白底上合成可见选区后只发送 RGB 三个通道，每发完一块就释放对应的内存页。子进程把 RGB 读到 Core Video 像素缓冲内，从后向前原地展开为不透明 BGRA，按实际行跨度定位每行。Vision 直接接收这个缓冲区。

### OCR 进程的启动与回收

- 进入独立 OCR 或截图内选字时，[Vision.m](../native/macos/Vision.m) 把准备请求放到串行队列。新进程先用 96 × 48 的白色缓冲让 Vision 加载模型。空白图不经过用户选区管道，结果也不发送给应用。直接提交的识别请求若没有可复用进程，会直接处理真实选区。
- 界面进程收到结果后读取一次识别进程的物理占用。输入达到 2,097,152 像素或子进程超过 96 MiB 时，立即关闭输入端，减少与贴图和保存操作同时占用内存的时间。读不到计数器时沿用原来的像素阈值。阈值只决定是否复用，无法限制 Vision 运行中的峰值。
- 回收后 3 秒内，下一次成功交给编辑器的新截图可触发一次空白图预热。普通启动、未确认的截图、取消截图和选区调整不会触发这条路径。串行队列按请求入队时间和执行时间共同判断，跳过等候旧识别期间提交的截图。截图自身不延长复用期。
- 低占用的小图请求可复用进程，空闲约 3 秒后关闭。每次准备或复用都会更新定时器编号，过期回调不会关闭另一个请求。预热超时且没有随后的正式请求时会终止预热进程。启动或通信失败会退回进程内识别。文字定位和扫码仍在界面进程。

## 回调与导出

- [events.rs](../src/events.rs) 定义异步结果和消息队列。macOS 的 `SnapRust::route_reply` 与 Windows 的 [Host](../src/app/windows.rs) 先匹配独立 OCR 会话，其余编辑结果交给当前编辑器的 [receive](../src/ui/editor/effects.rs)。编辑器核对会话编号后再更新弹窗、导出和识别状态。
- 选字请求使用独立编号。[Reader](../src/ui/editor/reader.rs) 只接收与 `pending_request` 匹配的回调。文字位置尚未返回时，重新拖选仍需等待同一份位置数据。已有位置数据时，重新拖选会取消上次识别和待执行的复制。关闭选字后，迟到的回复不会重新打开选字模式。
- macOS 上的 [ffi.rs](../src/platform/macos/ffi.rs) 与 [SnapRust.h](../native/macos/SnapRust.h) 描述同一套 ABI。[codes.rs](../src/platform/macos/codes.rs) 处理整数标签，[callbacks.rs](../src/platform/macos/callbacks.rs) 把借用的缓冲区转为 Rust 持有的数据。原生回调把结果送回主线程，避免在 AppKit 弹窗的嵌套事件循环中重新借用 GPUI 状态。
- [桌面导出](../src/output.rs) 在线程中调用[核心编码与文件写入](../crates/snaprust-core/src/output.rs)。复制前在主线程校验剪贴板版本。文件写入使用同目录临时文件。目标原本不存在时不覆盖新出现的同名文件。覆盖前再次核对文件身份，[Unix](../crates/snaprust-core/src/output/unix.rs) 使用设备与 inode，[Windows](../crates/snaprust-core/src/output/windows.rs) 使用卷序列号与文件 ID，并拒绝重解析点。
- 导出工作线程只回传编码和写入结果。贴图由平台窗口独立持有，编辑器关闭时无需再传递整张合成图。

## 接入 Windows 桌面功能

先读 [EditorServices](../src/platform.rs) 和 [Windows 的 SERVICES](../src/platform/windows/mod.rs)。每个后端用编译期常量声明自身能力。未接入的服务保留为 `None`，工具栏和按键通过 `supports` 统一判断。添加一项功能时同时覆盖正常返回、取消、失败和迟到回调。

1. 托盘、热键和原生选区由 Windows 后端提供。增补桌面功能时继续使用 [Windows 事件循环](../src/app/windows.rs)，验证混合 DPI 和负坐标。
2. `SERVICES.capture` 处理 [CaptureRequest](../crates/snaprust-core/src/actions.rs) 的三种请求。接入**贴图**服务 `pin` 时传入原始合成图与逻辑位置，独立持有图像直到贴图关闭。若增加共享纹理实现，在 `FrozenFrame` 内封装资源所有权，在 `mount` 中接入窗口。
3. 接入**文字标注**时要一起提供焦点准备、输入、提交、字形测量和绘制，保证输入位置与导出一致。**识别服务**要能处理底图选区和合成图。两种服务都须在主线程处理窗口操作，耗时任务放到后台，结果通过 `events::reply` 送回原会话或选字请求。

## 从改动找到测试

| 要改的地方 | 先读 | 如何验证 |
|---|---|---|
| 框选、标注、撤销、PNG 读写 | [核心库](../crates/snaprust-core/src/lib.rs) | `cargo test --locked -p snaprust-core` |
| 长图拼接与控制 | [像素用例](../crates/snaprust-core/src/scroll/tests.rs)、[macOS 控制条](../tests/scroll_capture.m)、[Windows 实机回归](../scripts/windows/test-scroll.ps1) | `cargo test --locked -p snaprust-core scroll::`，macOS 另运行 `./tests/scroll_capture.sh`，Windows 获准采集测试文档后运行 `.\scripts\windows\test-scroll.ps1 -Full` |
| 编辑器与平台能力 | [editor.rs](../src/ui/editor.rs)、[platform.rs](../src/platform.rs) | `cargo test --locked -p snaprust`，再验证对应平台的窗口与按键 |
| macOS 浮动条、标注、识别和回调 | [launcher.rs](../src/ui/home/launcher.rs)、[Vision.m](../native/macos/Vision.m) | [check.sh](../scripts/check.sh) 的 `--visual` 模式 |
| macOS 贴图与快捷键 | [PinController.m](../native/macos/desktop/PinController.m) | `./tests/pin_escape.sh`、`./tests/shortcuts.sh`，再手动检查跨应用焦点 |
| Windows 托盘与 PNG 编辑 | [windows.rs](../src/app/windows.rs)、[file.rs](../src/app/file.rs)、[clipboard.rs](../src/platform/windows/clipboard.rs) | 用 MSVC 和 Windows SDK 执行 [check-windows.ps1](../scripts/check-windows.ps1)，再按 [实机清单](windows.md) 验证框选、取消和输出 |

跨目标类型检查只能验证编译路径。Windows 上的安装、实际渲染和性能验收需要在 Windows 设备上单独完成。

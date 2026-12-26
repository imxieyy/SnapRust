# macOS 1.0.0 更新待办

本轮 [ed0f8a2](https://github.com/imxieyy/SnapRust/commit/ed0f8a247b55530ca1c633cef64d18c31c45a1e1) 已合入工具栏设置、标注二次编辑和分区重绘。Windows 已完成原生验证。macOS 相关 Rust 代码只在 Windows 上做过部分接口模拟检查，AppKit、Core Text 和实际窗口交互仍待 Mac 验证。发布页的 [现有 DMG 对应 d58461e](https://github.com/imxieyy/SnapRust/tree/d58461e0ae53942f0559ba5c476cce6cd82f659a)，不含本轮改动。

## 1. 编译和离屏验证

在 Apple Silicon Mac 的图形会话里，从最新 `master` 运行以下命令。保留本次构建的完整提交号。先用合成图和项目自带的样例，实机截图与剪贴板测试只在得到明确许可后进行。

```sh
git rev-parse HEAD
./scripts/check.sh --visual
cargo test --locked --release -p snaprust --bin snaprust -- --ignored --exact ui::editor::preview::measure::drag_preview --nocapture --test-threads=1
./scripts/package.sh dist/macos-check
codesign --verify --strict --verbose=2 dist/macos-check/SnapRust.app
```

- [ ] 确认 Rust 测试、Clippy、Objective-C 编译、原生回归和隐藏窗口渲染均通过。核对 Swift 图标脚本、应用包及签名验证结果。
- [ ] 检查设置窗口四页的浅色、深色预览。「工具栏顺序」分别检查选区和浮动两种布局，注意长标题、录制键位、首尾移动按钮与滚动条是否遮挡。
- [ ] 在 4K 合成图上记录对角标注、20 段文字、长画笔和整区预览的中位数与 P95。核对末帧与导出像素及撤销结果。单列 Mac 数据，CPU 基准不能代替实际窗口流畅度检查。

## 2. 实机验收

- [ ] **工具栏和快捷键**　从菜单栏和齿轮打开设置。两栏分别改顺序、录制快捷键，检查右键调整、工具提示和重启后的顺序。验证冲突、Esc 取消录制、Delete 清除，以及恢复本栏顺序后保留键位。
- [ ] **标注编辑与输入法**　选中已有标注并移动、调整尺寸、改色、删除、撤销和重做。双击已有文字应带回原文。按[中文输入法回归](../CONTRIBUTING.md#中文输入法回归)检查首字母、候选窗、换行、取消和确认，避免重复生成文字。
- [ ] **预览与导出**　在 Retina 和外接屏上移动相隔较远及互相重叠的标注，再改变选区、重截同尺寸图片。核对文字边缘、马赛克、实色遮盖与贴图、导出的位置和像素。长截图切换全览与细节，检查滚动时是否有接缝、残影或错位。
- [ ] **贴图与焦点**　Windows 本轮调整仅适用于 Win32。用 macOS 自己的窗口链路分别验证直接贴图、编辑后贴图和多张贴图切换。新建或点击贴图后 Esc 只关闭当前贴图，切换到其他应用后不能抢回焦点。检查取消与权限拒绝后的恢复。
- [ ] 记录系统版本、机型、屏幕缩放、通过项、未通过项与复测结论，单列 Code Review 和 Sonar 结果。

## 3. 发布 DMG

- [ ] 解决本轮发现的问题并重新运行受影响的检查，确认实际打包提交。核对 Cargo 版本、Info.plist、签名和 `Contents/Resources` 里的 `LICENSE`、`THIRD_PARTY_NOTICES.txt`。
- [ ] `package.sh` 生成应用包。另行制作 Apple Silicon DMG，验证挂载、包内签名和首次启动，计算 `shasum -a 256 SnapRust-1.0.0-arm64.dmg`。
- [ ] 更新 [v1.0.0 发布页](https://github.com/imxieyy/SnapRust/releases/tag/v1.0.0) 的 macOS 下载、实际提交、对应源码 ZIP、SHA-256 和签名说明，保留历史源码与本轮 Windows 包。下载复核后更新 README 的版本提示及本清单。

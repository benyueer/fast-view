# Windows 边缘触发窗口切换器（Rust 实现）开发文档

## 一、项目目标

开发一个 Windows 平台的常驻后台应用，实现类似系统任务切换器（Alt+Tab）的增强功能：

* 无主界面运行
* 鼠标触碰屏幕边缘时显示窗口选择 UI
* 展示当前可见应用窗口（包含最小化窗口）
* 点击窗口缩略图可切换到对应应用
* 鼠标离开 UI 自动隐藏
* 具有平滑动画效果

---

## 二、技术约束（必须遵守）

### 技术栈

* 编程语言：Rust
* Windows API：使用 `windows-rs`
* 不允许使用：

  * Tauri
  * Electron
  * Qt
  * 任何 WebView/UI 框架

### 必须使用

* Win32 API
* DWM（Desktop Window Manager）用于窗口缩略图

---

## 三、核心功能需求

### 1. 应用形态

* 程序启动后：

  * 不显示主窗口
  * 常驻后台
  * 在系统托盘显示图标
* 托盘菜单：

  * Exit（退出程序）

---

### 2. 边缘触发 UI

#### 行为

* 当鼠标移动到屏幕边缘（距离 ≤ 2px）时触发 UI
* 支持四个边缘（至少实现一个，例如顶部）

#### 触发机制

* 使用 `GetCursorPos` 轮询（约 60FPS）
* 必须实现：

  * 延迟触发（150~300ms）
  * 防抖（避免频繁触发）

---

### 3. Overlay UI（核心）

#### 窗口要求

创建一个覆盖层窗口（overlay），要求：

* 无边框（WS_POPUP）
* 最顶层（WS_EX_TOPMOST）
* 不出现在 Alt+Tab（WS_EX_TOOLWINDOW）
* 不抢焦点（WS_EX_NOACTIVATE）【非常重要】
* 支持透明（WS_EX_LAYERED）

---

### 4. 窗口列表获取

#### 数据来源

使用 Win32 API：

* EnumWindows
* IsWindowVisible
* GetWindowTextW
* GetWindowLongPtrW
* DwmGetWindowAttribute（DWMWA_CLOAKED）

#### 过滤规则（必须严格执行）

仅保留“用户可见应用窗口”：

* 可见窗口
* 无 parent（顶层窗口）
* 非工具窗口（排除 WS_EX_TOOLWINDOW）
* 未被 cloaked（排除 UWP 隐藏窗口）
* 标题非空

必须包含：

* 最小化窗口（IsIconic）

---

### 5. 窗口排序（重要）

窗口必须按 Z-order 排序：

* 使用 `GetWindow(hwnd, GW_HWNDPREV)`
* 当前前台窗口应排在最前

---

### 6. UI 展示

#### 布局

* 网格布局（grid）
* 自动计算：

```
cols = sqrt(n)
rows = ceil(n / cols)
```

#### 每个窗口项包含：

* 窗口缩略图（必须）
* 窗口标题

---

### 7. 缩略图实现（关键）

必须使用：

* DwmRegisterThumbnail
* DwmUpdateThumbnailProperties

要求：

* 支持最小化窗口
* 实时预览
* 正确映射到 overlay 中的矩形区域

禁止使用：

* PrintWindow
* BitBlt

---

### 8. 交互行为

#### 鼠标行为

* Hover：

  * 高亮当前窗口
  * 轻微放大（scale）

* Click：

  * 激活对应窗口：

    * 若最小化 → ShowWindow(SW_RESTORE)
    * SetForegroundWindow
  * 隐藏 overlay UI

---

### 9. UI 自动隐藏

触发条件：

* 鼠标移出 UI 区域
* 点击窗口后

要求：

* 延迟约 150~200ms
* 防止闪烁

---

### 10. 动画要求

#### UI 出现

* opacity: 0 → 1
* scale: 0.95 → 1
* duration: 120~180ms

#### UI 消失

* opacity: 1 → 0
* duration: 100ms

#### hover 动画

* scale: 1 → 1.05

实现方式：

* 使用 `UpdateLayeredWindow` 或自绘动画

---

## 四、系统模块设计

### 1. Window Manager

负责：

* 枚举窗口
* 过滤
* 排序
* 提供窗口数据结构

---

### 2. Edge Trigger

负责：

* 鼠标位置检测
* 边缘判断
* 触发 UI 显示

---

### 3. Overlay Renderer

负责：

* 创建 overlay 窗口
* 渲染网格 UI
* 管理动画
* 管理 DWM thumbnails

---

### 4. Interaction Handler

负责：

* 鼠标 hover
* 点击检测
* UI 隐藏逻辑

---

### 5. Tray Manager

负责：

* 系统托盘图标
* 退出菜单

---

## 五、关键难点提示（必须重点处理）

### 1. 不抢焦点窗口

必须使用：

* WS_EX_NOACTIVATE

否则会导致：

* UI 出现时抢焦点
* 用户体验严重下降

---

### 2. DWM Thumbnail 坐标问题

需要注意：

* 缩略图目标矩形必须与 UI 布局同步
* DPI 缩放问题
* 多显示器坐标

---

### 3. 多显示器支持（可选优化）

* 使用 EnumDisplayMonitors
* 正确识别当前鼠标所在屏幕

---

### 4. 全屏应用兼容性

某些全屏应用可能：

* 无法被 overlay 覆盖
* 需要优雅降级（不显示 UI）

---

## 六、开发阶段建议

### Phase 1（MVP）

* 枚举窗口（文本列表）
* 边缘触发
* overlay 显示/隐藏
* 点击切换窗口

### Phase 2

* 网格 UI
* 动画
* hover 效果

### Phase 3

* DWM 缩略图
* 多屏支持
* DPI 适配

---

## 七、代码输出要求

请输出：

1. 完整 Rust 项目结构
2. 可运行的最小版本（MVP）
3. 分模块实现代码：

   * window_manager.rs
   * overlay.rs
   * edge_trigger.rs
   * main.rs
4. 所有 Win32 调用必须基于 windows-rs
5. 代码需可编译运行（Windows 10/11）

---

## 八、额外要求

* 代码需结构清晰
* 避免 unsafe 滥用（仅限 Win32 调用）
* 添加必要注释说明关键 API
* 优先保证功能正确，再优化性能

---

## 九、目标效果（最终）

一个：

* 无 UI 常驻后台工具
* 鼠标触边弹出窗口选择器
* 类似 Alt+Tab，但更快速直观
* 动画流畅、无闪烁
* 支持最小化窗口预览

---

END

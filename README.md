<div align="center">

<img src="src-tauri/icons/icon.png" width="96" alt="">

# SnipTranslate

用 Snipaste 框选文字，松开鼠标，译文就贴在原处

[![works with Snipaste](https://img.shields.io/badge/works%20with-Snipaste-2C7BE5)](https://www.snipaste.com)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app)
[![MIT](https://img.shields.io/badge/license-MIT-2EA043)](LICENSE)
[![Release](https://img.shields.io/github/v/release/conezcc/SnipTranslate)](https://github.com/conezcc/SnipTranslate/releases/latest)

</div>

SnipTranslate 是和 Snipaste 配合使用的截图翻译工具。在 Snipaste 里用快捷键框选屏幕上的一块区域，松开鼠标，SnipTranslate 就在同一位置弹出一张置顶的贴图，由大模型识别图里的文字并翻译，再把译文按原文的位置、颜色和字号盖在贴图上。译文边翻译边出现，可以像普通文本一样选中和复制。目前实现了 Windows 版。

<table>
  <tr>
    <th width="50%">框选的区域</th>
    <th width="50%">弹出的贴图</th>
  </tr>
  <tr>
    <td><img src="docs/images/english-source.png" alt="英文原图"></td>
    <td><img src="docs/images/english-translated.png" alt="译成简体中文的贴图"></td>
  </tr>
</table>

## 与 Snipaste 配合

只要在 Snipaste 里加一条自定义快捷键，用它框选，翻译贴图就接在 Snipaste 的截图后面出现。

- **松开鼠标就出现**：贴图在 Snipaste 的截图遮罩收起之前就已显示，直接以完整大小出现，没有窗口动画，中间不露出桌面。
- **位置完全重合**：贴图落在 Snipaste 框选的位置上，图像与屏幕像素一一对应，多显示器和不同 DPI 下都准确。
- **内容是框选时的画面**：贴图用的是 Snipaste 框选时冻结的画面，之后屏幕上的变化不影响它。
- **不打扰 Snipaste**：Snipaste 保存截图时不弹通知。SnipTranslate 只读取 Snipaste 保存的截图和运行日志 `splog.txt`（从中取截图位置），不注入、不修改 Snipaste 的程序和配置。

## 功能

贴图保留原图的样子，只把需要翻译的文字换成译文。

- **原位排版**：译文沿用原文的底色、文字颜色和实际字号，同一级别的文字用同一个字号。放不下时先占用右侧和下方的空白，再缩小这一块。已经是目标语言的文字不覆盖。
- **流式显示**：模型每识别出一块文字就立即显示，贴图上的细进度条显示翻译进度。
- **选择和复制**：在文字上拖动选择，可以跨块。按 Tab 切换到原文视图，识别出的原文同样可以复制。
- **目标语言**：截图里只有母语时译成第一语言，其他情况译成母语。右键菜单可以给当前贴图另选目标语言。
- **假名**：日文汉字上方标注平假名，读音按上下文确定，复制时不带假名。
- **字体**：按语言配置字体和回退顺序，或者由模型按截图从已安装的字体里为每块文字挑选字体。
- **缩放**：拖边缘或滚动滚轮等比缩放，任意比例下文字清晰，不超出图片。

中文截图译成日文并标注假名：

<table>
  <tr>
    <th width="50%">框选的区域</th>
    <th width="50%">弹出的贴图</th>
  </tr>
  <tr>
    <td><img src="docs/images/chinese-source.png" alt="中文原图"></td>
    <td><img src="docs/images/chinese-furigana.png" alt="译成日文并标注假名的贴图"></td>
  </tr>
</table>

## 安装

目前实现了 Windows 版，支持 Windows 10 和 11。

从 [Releases](https://github.com/conezcc/SnipTranslate/releases/latest) 下载 `SnipTranslate_<版本>_x64-setup.exe` 并运行，安装到当前用户，不需要管理员权限。安装包没有签名，SmartScreen 拦截时点“更多信息”，再点“仍要运行”。

卸载在 Windows 的“设置 → 应用 → 已安装的应用”里进行，配置目录会保留。

## 使用

第一次使用先填 API key，再在 Snipaste 里加一条自定义快捷键。

1. 启动 SnipTranslate，任务栏通知区域出现它的图标。单击图标打开设置，在“Claude 连接”页填入 API key。
2. 在“翻译语言”页设置母语、第一语言和第二语言，默认是简体中文、英语和日语。
3. 在 Snipaste 专业版的“首选项 → 控制”里新增一条自定义快捷键，命令填下面这行，再给它设一个按键。设置窗口“通用”页的“响应 Snipaste 截图”开关下面也有这条命令，可以直接复制。

   ```
   snip -o %TEMP%\SnipTranslate.png;silent
   ```

   `%TEMP%` 由 Snipaste 展开成当前用户的临时目录，`silent` 让 Snipaste 保存截图时不弹通知。

4. 按这个快捷键框选区域，松开鼠标后贴图出现在原处，译文随后逐块出现。

**命令行**\
不用 Snipaste 时，其他截图工具或脚本可以通过安装目录下的 `sniptranslate.exe` 弹出贴图：

```
%LOCALAPPDATA%\SnipTranslate\sniptranslate.exe X Y W H [IMAGE]
```

`X Y W H` 是屏幕矩形，单位是虚拟桌面的物理像素，副屏在主屏左侧或上方时坐标可以为负。给了 `IMAGE`（PNG 或 JPEG）就显示这张图，否则截取这块区域。贴图关闭后进程退出。

## 贴图操作

在没有文字的地方操作贴图本身，在文字上操作译文。

| 操作 | 方式 |
| --- | --- |
| 移动 | 在没有文字的地方拖动，可以拖到屏幕外 |
| 缩放 | 拖边缘或角，或滚动滚轮 |
| 选择文字 | 在文字上拖动，可以跨块；Ctrl+A 全选 |
| 复制 | Ctrl+C，按阅读顺序复制，块之间换行 |
| 切换原文 | Tab |
| 关闭 | Esc |
| 右键菜单 | 复制、原文、假名、目标语言、重试、设置、关闭 |

## 设置与数据

配置和 API key 只保存在本机。

- 配置文件 `settings.json` 在 `%APPDATA%\SnipTranslate`。环境变量 `SNIPTRANSLATE_HOME` 可以改用其他目录，便于便携使用，或者试用时不影响现有配置。
- API key 不写进配置文件，用 DPAPI 加密后存为配置目录下的 `apikey.bin`。
- 模型目前通过 Claude API 调用，默认 `claude-opus-5-5`，Effort 默认 low。Base URL 留空时使用官方地址。
- “提示词”页的系统提示词没改过时跟随程序内置的默认值，可以用以下占位符：
  - `{native}`：母语
  - `{first}`：第一语言
  - `{second}`：第二语言
  - `{target}`：本次的目标语言
- 翻译偏好可以添加多条，每条单独启用或停用，启用的偏好随翻译请求一起发送。
- 开机启动写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`。

## 开发

SnipTranslate 基于 Tauri 2：贴图是原生窗口，图像和文字用 wgpu 在 GPU 上绘制，文字排版用 cosmic-text；设置窗口用 React 和 Mantine。完整的行为规格见 [SPEC.md](SPEC.md)。

开发前按 Tauri 文档安装[前置依赖](https://v2.tauri.app/start/prerequisites/)：Microsoft C++ 生成工具、WebView2 和 Rust，再安装 [Node.js](https://nodejs.org/)。

```powershell
npm install
npm run tauri dev                          # 常驻模式
npm run tauri dev -- -- X Y W H [IMAGE]    # 弹出一张贴图
```

```powershell
npm test                                   # 前端测试
npm run lint                               # ESLint
cd src-tauri; cargo test --workspace       # Rust 测试
```

`cargo test --workspace` 包括核心库的单元测试和贴图的快照测试。快照测试在测试里合成截图，用预设的翻译结果，不调用 API，再用贴图的绘制代码离屏渲染，PNG 写到 `artifacts/snapshots/`。快照测试需要 Windows 和显卡。

**构建和发布**\
`npm run tauri build` 在 `src-tauri/target/release/bundle/nsis/` 下生成安装包，版本号取 `src-tauri/tauri.conf.json` 里的 `version`。推送 `v<版本号>` 形式的 tag，或者在 GitHub 的 Actions 页手动运行 Release，[release workflow](.github/workflows/release.yml) 会在 GitHub Actions 上构建安装包，发布为 `v<版本号>` 的 Release。

应用图标由 `src-tauri/icons/icon.svg` 生成：`npx tauri icon src-tauri/icons/icon.svg`。

<details>
<summary>代码结构</summary>

```
src/                        设置窗口（React + Mantine）
src-tauri/core/             平台无关的核心库，不依赖 Tauri，可在任一平台单元测试
  settings  prompts         配置模型和 JSON 存储；默认提示词和提示词生成
  model  output             模型请求与错误；流式输出解析
  translation  target       翻译流程（输入流式文本、输出文字块和目标语言）；目标语言判定
  furigana  progress        读音请求与解析；进度
  analyzer  layout          从像素读取文字块的行、颜色、实际字号和右侧空白；字号分级和逐块排版
  pixels  payload           图像；发给模型的图像编码
  geometry  snipaste        贴图位置和等比缩放；Snipaste 日志解析
src-tauri/src/              应用
  pin  session  overlay     贴图窗口与交互；翻译会话；叠加层文字、选择和绘制图层
  render  text              GPU 绘制（图像、矩形、文字，可离屏渲染）；字体与排版
  claude                    Claude API 流式调用
  host  commands  tray      应用状态与设置窗口；设置窗口调用的命令；托盘
  platform/windows|macos    平台实现：贴图窗口、截屏、密钥存储、截图来源
  snapshots                 离屏快照测试
```

平台相关的能力（贴图窗口的消息处理、截屏、密钥存储、截图来源、默认字体）都在 `platform` 模块之后，每个平台一个子模块，编译时选择。增加 Linux 时新增一个子模块；增加新的截图来源时在平台模块的 `SNIP_SOURCES` 里登记，设置窗口会按来源自动列出开关。

</details>

## 许可证

SnipTranslate 以 [MIT 许可证](LICENSE) 发布。

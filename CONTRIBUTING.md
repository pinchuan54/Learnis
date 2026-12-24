# 参与开发

感谢关注 Learnis！发现问题或有想法，欢迎在 [Issues](https://github.com/pinchuan54/Learnis/issues) 里提出。想直接改代码的话，建议先开一个 issue 说明要做什么，再提交 Pull Request。动代码之前请先读[代码规范](docs/code-rules.md)：改动的边界、代码放在哪、有哪些现成的接口、皮肤和优化怎么做，都写在那里。

## 环境要求

- [Node.js](https://nodejs.org/) 20.19 及以上
- [Rust](https://www.rust-lang.org/tools/install) 稳定版（1.90 及以上）
- Windows：Microsoft C++ 生成工具（勾选「使用 C++ 的桌面开发」）与 WebView2 运行时（Windows 11 已自带）
- Linux：`libwebkit2gtk-4.1-dev`、`libayatana-appindicator3-dev`、`librsvg2-dev`

详见 [Tauri 环境准备](https://tauri.app/start/prerequisites/)。

## 常用命令

```bash
npm install          # 安装依赖
npm run tauri dev    # 启动桌面应用（开发模式，支持热更新）
npm run dev          # 只在浏览器中预览界面（没有窗口按钮）
npm run tauri build  # 构建安装包
```

开发版和正式版使用各自的数据库（应用数据目录下的 `learnis-dev.db` 与 `learnis.db`），互不影响。

### 构建安装包

安装包会附带自动更新用的签名，构建时需要在环境变量 `TAURI_SIGNING_PRIVATE_KEY` 中提供签名私钥。没有私钥时，可以把 `src-tauri/tauri.conf.json` 中的 `createUpdaterArtifacts` 改为 `false` 再构建（这样构建出的安装包不能用于发布更新）。

`npm run build:dev` 打的是本地测试包：不生成更新签名，编号形如 `v0.2.4-dev.1`，安装包放在 `src-tauri/target/dev-installer/`，不用于发布。

## 代码检查

提交前请确认 `npm run check` 和 `npm run build` 都能通过。

```bash
npm run check        # 一次性运行下面全部检查
npm run typecheck    # TypeScript 类型检查
npm run lint         # ESLint
npm run format:check # Prettier 格式检查（npm run format 自动修复）
npm test             # Vitest 单元测试
npm run rust:fmt     # Rust 格式检查
npm run rust:lint    # Clippy
npm run rust:test    # Rust 单元测试
```

PR 和 `main` 会在 Windows、Ubuntu 上自动跑同样的检查（`.github/workflows/check.yml`）。只开发和发布 Windows 版；macOS、Linux 只占位，没有在真机上试过，能不能编译、测试过不过只在 Ubuntu 上查。

改了界面代码，再跑一次截图对比，约半分钟（Windows，需要 Microsoft Edge 和 Node.js 22.18 以上）：

```bash
npm run check:ui                  # 当前代码和 main 比
npm run check:ui -- v0.3.7        # 和指定的版本比
npm run check:ui -- --only=悬浮窗 # 只比名字里有这几个字的画面
```

它用同一份假数据、同一时刻分别打开改动前后的页面，逐像素比较主窗口各页和悬浮窗，把不一样的画面拼成「旧 | 新 | 差异」存到 `src-tauri/target/ui-check/diff/`。有差别不一定是错，看图确认是不是想要的改动。整理代码时应该一处差别都没有。

## 架构

- **Rust 端是唯一的数据来源**：SQLite 存储、计划分配、计时、调整、统计都在 `src-tauri/src/domain` 中实现并配单元测试；前端只负责界面，通过命令读写数据。
- **引用方向**：页面和外壳（`pages`、`layouts`）→ 功能（`features`）→ 公共部分（`components`、`api`、`hooks`、`skin`、`theme`、`lib`），写反时 ESLint 会报错。写反了多半是放错了位置，挪过去即可。
- **平台差异只在一处**：直接调系统接口的代码都在 `src-tauri/src/platform/`，`win/` 是实现，`other.rs` 是别的平台的占位，接口一样，别处不判断平台。加新的系统能力时，两边都要写。
- **计时读数只有一份规则**：表上显示什么、进度到哪、什么时候变色、什么时候加「+」，主窗口由 `src/lib/readout.ts` 和 `src/lib/reading.ts` 算（拖动时每一帧都要），悬浮窗由后端 `src-tauri/src/float/reading.rs` 算。两边用同一张用例表 `src/lib/readout.cases.json` 测试，改规则先改这张表。
- **主窗口要看时才建**：关到托盘先藏着，留多久由设置定，到时间没再打开就销毁，网页引擎跟着退出。已经销毁的，看得出要打开时（鼠标移到托盘图标上、点了悬浮窗第一下）先建好藏着，10 秒没打开就销毁。销毁前页面交出自己停在哪，再打开时还原（`src-tauri/src/desktop/main_window.rs`、`src/layouts/useMainWindow.ts`）。所以要一直运行的事（提醒、跨天、快捷键）只能放后端；页面上关掉再打开还要在的临时状态用 `useKept`。
- **悬浮窗只管画**：显示什么、窗口摆在哪都由后端定（`src-tauri/src/float/`）。画面有两种，网页的（`src/float.ts`）和原生的（`float/native.rs`，不开浏览器，目前只有 Windows），都只画推来的内容，报告自己量到多大、按在哪个部件上。Windows 上用原生的，开不起来时自动换成网页的并记进日志；其他平台用网页的。设环境变量 `LEARNIS_FLOAT=web` 只用网页的，对比、排查问题时用。
- **计时器的样子是数据**：一个皮肤一个 JSON，放在 `skins/`，写明有哪些图层、各自跟着什么动，能用在主窗口还是悬浮窗、有哪些选项。放进去就会出现在设置和右键菜单里，不用改代码。格式定义在 `src/skin/format.ts`，播放器有两个：网页的在 `src/skin/`（主窗口和网页版悬浮窗用），原生的在 `src-tauri/src/skin/`，都不针对某个皮肤写代码。怎么写一个皮肤见 [skins/README.md](skins/README.md)。
- **样子和手感分开**：主窗口里拖着调时间，走到哪由 `src/features/timer/dial/` 按 `feel/` 里的手感预设逐帧算好，交给播放器摆上去；皮肤只标明哪些图层能拖（`grab`）。没在拖时播放器自己播，不逐帧画。
- **时间约定**：时间点存 UTC 毫秒；「哪一天」按设置中的时区计算，日界线为该时区 0 点，跨天的学习记录自动切分。
- **计时可靠**：只记录开始 / 结束时间戳和拖着调时间时按住了多久，关闭窗口、崩溃、重启都不会丢失计时。
- **目标 = 基础分配 − 调出 + 调入**：创建计划时均分到学习日；没学够的时长挂起，可均分、拆分或顺延；学超的部分只计入总时长。

## 目录结构

```
src/                 前端（React + TypeScript）
  api/               类型化的后端调用、数据查询（TanStack Query）、后台事件与窗口之间的同步
  components/        通用组件（图标）
    ui/              基础控件（按钮、面板、分段控件、开关、小日历、进度环、提示条）
  features/          功能模块：计划、月历、计时器、日详情、未达标调整、设置、检查更新、进出悬浮窗
  hooks/             通用 React 钩子
  layouts/           页面外壳（顶部导航栏、窗口按钮）
  pages/             各页面（今天 / 某天、月历、计划、设置）
  skin/              皮肤格式和网页播放器：把 skins/ 里的数据画出来
  theme/             外观（浅色 / 深色 / 跟随系统）
  lib/               与界面无关的计算：计时读数、日期、格式等（配单元测试）
  styles/            设计令牌、配色与通用区块样式
skins/               计时器的皮肤（数据），每个皮肤一个 JSON
float.html           悬浮窗页面，脚本是 src/float.ts：接鼠标，画面由皮肤播放器画，不用 React
public/              静态文件（渲染前应用外观的脚本）
docs/                代码规范
prototypes/          交互原型（独立网页，不参与构建）：timer-drag 是计时器拖动调时间的手感原型
scripts/             发版脚本（生成自动更新用的 latest.json、打本地测试包）、样式检查
  ui-check/          界面截图对比（npm run check:ui）
.github/images/      README 的界面图（浅色、深色各一份，用假数据截的）
src-tauri/src/       桌面端（Rust）
  db/                SQLite 连接与表结构迁移
  domain/            业务逻辑：计划分配、计时、调整、待办、设置、概览统计
  float/             悬浮窗：显示的内容和读数、摆放与拖动、右键菜单、两种画面（网页的、原生的）
  skin/              原生的皮肤播放器：把 skins/ 里的数据算成图和动作，不带平台代码
  desktop/           主窗口的开关、托盘、全局快捷键、计时监视（归零提醒、长时间提醒、跨天）、系统通知、开机自启与检查更新
  platform/          和操作系统直接打交道的代码：win 是实现，other 是别的平台的占位
  commands.rs        暴露给前端的命令
  time.rs            时区、日界线与跨天切分
```

## 提交规范

- **分支**：从最新的 `main` 拉出，命名为 `feat/<issue号>-简述`、`fix/<issue号>-简述`、`docs/…`、`chore/…`
- **提交信息**：`类型: 中文描述 (#issue号)`，类型用 `feat` / `fix` / `docs` / `refactor` / `test` / `chore` / `style` / `perf`，例如 `fix: 拖动调整时间时，顶部计时胶囊保持计时状态 (#46)`
- **Pull Request**：正文写关联的 issue（`Closes #n`）、改动内容和验证方式，合并时使用 squash
- **代码约定**：见[代码规范](docs/code-rules.md)

## 版本

版本号采用 `主版本.次版本.补丁` 格式（语义化版本），界面中补丁号为 0 时省略（`0.3.0` 显示为 v0.3）。新功能和明显的界面、行为变化升次版本号（v0.3、v0.4……），修复和小调整升补丁号（v0.3.1、v0.3.2……），每次升哪一段由维护者决定。每段都是独立的整数，v0.10 比 v0.9 新。每个版本的改动写在 [CHANGELOG.md](CHANGELOG.md)。

这条规则从 v0.2.9 开始执行，在这之前的版本不论功能还是修复都升补丁号。

## 贡献者

<table>
  <tr>
    <td align="center">
      <a href="https://github.com/pinchuan54">
        <img src="https://github.com/pinchuan54.png?size=160" width="80" height="80" alt="pinchuan54" /><br />
        <sub><b>pinchuan54</b></sub>
      </a>
    </td>
    <td align="center">
      <a href="https://github.com/claude">
        <img src="https://github.com/claude.png?size=160" width="80" height="80" alt="Claude" /><br />
        <sub><b>Claude</b></sub>
      </a>
    </td>
  </tr>
</table>

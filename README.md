<div align="center">
  <img src="src-tauri/icons/icon.png" alt="YIERBUBU 一二和布布" width="88" height="88" />
  <h1>YIERBUBU · 一二和布布</h1>
  <p><a href="https://github.com/cyl6/YIERBUBU/releases/download/v0.1.0/YIERBUBU.exe"><strong>下载 Windows 便携版 YIERBUBU.exe</strong></a> · 下载后双击运行</p>
  <p>
    <strong>轻量透明置顶的「一二和布布」桌面敲键盘宠物</strong><br />
    <sub>Rust + Tauri v2 + TypeScript Canvas 2D 打造 · 双角色交接换班 · 3D 透视按键投影 · 揉头爆汗互动 · 5 种生态摸鱼彩蛋</sub>
  </p>

  <p>
    <img src="https://img.shields.io/badge/Version-v0.1.0-f28ba6?style=flat-square" alt="Version v0.1.0" />
    <img src="https://img.shields.io/badge/Tauri-v2%20%2B%20Rust-c98660?style=flat-square&logo=tauri&logoColor=fff" alt="Tauri v2 + Rust" />
    <img src="https://img.shields.io/badge/Frontend-TypeScript%20%2B%20Canvas%202D-583a2e?style=flat-square&logo=typescript&logoColor=fff" alt="TypeScript + Canvas 2D" />
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20%7C%20Web%20%E9%A2%84%E8%A7%88-818cf8?style=flat-square" alt="Platform Windows & Web" />
    <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-22c55e?style=flat-square" alt="MIT License" /></a>
  </p>

  <p>
    <a href="#demos"><strong>🎬 实机动态演示</strong></a> &nbsp;·&nbsp;
    <a href="#features"><strong>✨ 特色动画与彩蛋</strong></a> &nbsp;·&nbsp;
    <a href="#interactions"><strong>🎮 交互与待机机制</strong></a> &nbsp;·&nbsp;
    <a href="#settings"><strong>⚙️ 设置与系统托盘</strong></a> &nbsp;·&nbsp;
    <a href="#quickstart"><strong>🛠️ 运行与打包安装</strong></a>
  </p>
</div>

<br />

## v0.1.0 中文更新说明

### 功能与体验

- 加入一二、布布双角色和切换动画，完善键帽按压、按键投影、视线跟随、鼠标跟踪和摸头互动。支持切换键鼠朝向、调节缩放和透明度。
- 增加出场、蹬桌下班以及摸鱼、玩手机、喝茶、喝珍珠奶茶和趴睡动作，完善闲置动作轮换、唤醒和减少动态效果时的表现。
- 完善 Windows 和 macOS 的全局键鼠响应、桌宠菜单和设置。支持托盘或 Dock 恢复、暂停响应、鼠标穿透、重置位置、单实例和开机启动。改进设置保存、错误提示和重试。
- 鼠标移动和滚轮都能触发握鼠标，最后一次动作后保留 5 秒再松手。修复 Windows 后台输入、窗口边框、滚动条、画布焦点描边和退出动画残影。
- 补充带动图的使用说明、自动化回归测试和 Windows 打包流程。

### 性能优化

- 修复转入趴睡时的重复绘制，稳定睡姿降至 15 帧每秒。隐藏或暂停时停止持续重绘，复用键盘绘制缓存，并在空闲时预加载退出动画。
- 隐藏、暂停或设置窗口聚焦时停止原生键鼠监听。桌宠可见、未暂停且设置窗口失焦后重新订阅。
- Windows 可见暂停满 60 秒后启用 WebView2 低内存模式，并回收关闭的右键菜单。连续隐藏满 60 秒后挂起主 WebView2，同时回收关闭的菜单。提前显示会取消计时，再次隐藏重新计时，下一次右键按需重建菜单。

### 实测结果

- 一小时对照完成 20 组、40 次恢复。菜单回收的配对中位收益为 13.4 MiB 私有工作集和 22.3 MiB 私有提交。托盘恢复首帧中位数从 63.8 毫秒变为 62.8 毫秒。
- 首次右键可用的中位耗时从 36 毫秒变为 228 毫秒。对照中的冷打开耗时 171–625 毫秒，边界测试另有一次约 1.95 秒。
- 临近 60 秒提前显示、快速再隐藏、托盘恢复及首次右键均通过验证。恢复后的首个按键、鼠标移动和滚轮回放全部通过，18 项前端回归通过。正式便携包通过启动、隐藏回收、恢复显示和菜单重建实测。

<a id="demos"></a>

## 🎬 实机动态演示

<table>
  <tr>
    <td align="center" width="50%" valign="top">
      <img src="docs/demos/hero-yier-typing.webp" alt="一二实时敲键、粉光透视按键投影、连击爆汗与揉头互动演示" width="100%" />
      <br />
      <strong>🐼 一二 · 实时敲键 × 粉光投影 × 爆汗 &amp; 揉头</strong>
      <br />
      <sub>全局键鼠实时同步 · 连续速打 3 秒触发努力爆汗 · 左键按头软弹揉头</sub>
    </td>
    <td align="center" width="50%" valign="top">
      <img src="docs/demos/hero-character-switch.webp" alt="一二与布布双角色 4.7 秒专属交接换班及布布白光按键投影演示" width="100%" />
      <br />
      <strong>🔄 一二 ↔ 布布 · 4.7s 专属交接换班动画</strong>
      <br />
      <sub>跳下转椅跑动击掌交接 · 一二粉白键帽粉光 / 布布经典灰键帽白光</sub>
    </td>
  </tr>
</table>

---

<a id="features"></a>

## ✨ 核心特性与动态彩蛋

<table>
  <tr>
    <td align="center" width="50%" valign="top">
      <img src="docs/demos/demo-entrance-exit.webp" alt="开机从键盘后粗现出场与托盘退出一脚蹬桌下班动画演示" width="100%" />
      <br />
      <strong>✨ 开机「粗现」出场 × 🚪 托盘「蹬桌下班」退场</strong>
      <br />
      <sub>启动时从键盘后探头粗现就座 · 托盘退出时皱眉一脚蹬飞键盘，手写「下班」潇洒离场</sub>
    </td>
    <td align="center" width="50%" valign="top">
      <img src="docs/demos/demo-idle-fishing-phone.webp" alt="长待机自动轮换：一二转椅摸鱼与布布左右放风偷偷玩手机演示" width="100%" />
      <br />
      <strong>🐟 长待机轮换：转椅摸鱼 × 📱 偷偷玩手机</strong>
      <br />
      <sub>无操作满 2 分钟自动轮换：滑离工位翘脚拍大鱼「摸鱼中…」，或左右放风偷偷低头刷手机</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%" valign="top">
      <img src="docs/demos/demo-idle-drinks.webp" alt="短待机随机小憩：一二喝热茶与布布吸珍珠奶茶演示" width="100%" />
      <br />
      <strong>☕ 短待机小憩：喝热茶 × 🧋 吸珍珠奶茶</strong>
      <br />
      <sub>闲置 25–45 秒随机触发：端起热茶吹气啜饮露笑颜，或举起珍珠奶茶猛吸「滋~」</sub>
    </td>
    <td align="center" width="50%" valign="top">
      <img src="docs/demos/demo-sleep-settings.webp" alt="深夜或深度挂机趴桌打瞌睡惊醒以及独立设置窗与系统托盘预览" width="100%" />
      <br />
      <strong>💤 深夜趴睡惊醒 × ⚙️ 独立设置窗 &amp; 托盘控制</strong>
      <br />
      <sub>深夜或久坐不动自动趴桌飘 Zzz，键鼠一动立即惊醒回工位；从桌宠右键菜单进入设置</sub>
    </td>
  </tr>
</table>

- **🐼🐻 一二 & 布布双角色 + 交接换班**：依据标准三视图精细绘制，两只角色拥有专属配色键帽、小鼠与办公转椅；切换角色时完整播放 4.7 秒跳椅击掌换班动画。
- **⌨️ 全局键鼠同步 + 视线追踪 + 疾速爆汗**：即使焦点在其他应用，桌宠依然实时跟敲按键、滑动鼠标并随键位方向转动视线；连续快速敲击超过 3 秒还会努力冒汗。
- **✨ 3D 透视按键投影（默认关闭）**：开启后敲击键帽会沿原透视向上放大并伴随立体光柱淡出——**一二**为键帽同款粉光，**布布**为清爽白光。
- **🫶 治愈揉头 & 自由拖拽**：左键按住头部移动即可揉头（脑袋随方向软弹摇摆并眯眼享受），拖动身体或键盘自由摆放窗口位置，轻点键帽也能直接敲键。
- **🐟 5 种生态待机彩蛋 + 仪式感出入场**：覆盖喝热茶、喝珍珠奶茶、转椅摸鱼、放风玩手机、深夜趴桌打瞌睡，以及开机「粗现」与退出「蹬桌下班」专属演出。
- **🪶 轻量原生体验 & 无障碍适配**：透明无边框、不占任务栏、多屏位置记忆、防越界缩放，并自动尊重系统 `prefers-reduced-motion` 减弱动态效果设置。

---

<a id="interactions"></a>

## 🎮 交互操作与生态待机机制

### 桌面交互一览

| 操作方式 | 触发效果 |
| --- | --- |
| **左键按住头部拖动** | 揉一二 / 布布的头，脑袋随拖动方向软弹摇摆 |
| **左键拖动身体或键盘** | 自由移动透明桌宠窗口，自动记住跨屏位置 |
| **轻点桌宠键帽** | 直接触发对应键帽敲击与按键投影 |
| **全局敲键盘 / 移鼠标 / 滚轮** | 后台应用正常接收输入，桌宠实时同步敲键、握鼠与唤醒待机 |
| **右键点击角色（Windows / macOS）** | 打开快捷菜单，可进入设置、隐藏桌宠、暂停键鼠响应、开启鼠标穿透、重置位置或退出 |
| **右键点击 macOS 程序坞中的桌宠图标** | 显示已隐藏的桌宠，或关闭鼠标穿透以恢复点击 |
| **桌宠已隐藏或开启穿透时点按 macOS 程序坞图标** | 重新显示桌宠并恢复鼠标点击 |
| **右键点击系统托盘图标** | 呼出 Windows 托盘快捷菜单（显示/隐藏、暂停、穿透、重置、退出） |

### 生态待机时间轴

| 待机阶段 | 触发条件 | 演出动作 |
| --- | --- | --- |
| **短待机小憩** | 闲置 25–45 秒（35% 概率，3 分钟冷却） | 随机播放 **☕ 喝热茶** 或 **🧋 喝珍珠奶茶** |
| **长待机摸鱼** | 常规时段连续无操作满 2 分钟 | 自动轮换 **🐟 转椅摸鱼** 与 **📱 偷偷玩手机** |
| **深夜 / 深度打盹** | 深夜 `23:00–05:00` 满 2 分钟，或任意时段满 8 分钟 | 进入 **💤 趴桌打瞌睡**（飘 Zzz），任意键鼠输入即刻惊醒回工位 |

---

<a id="settings"></a>

## ⚙️ 独立设置与系统托盘

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>🎛️ 独立设置窗口（右键角色后选择「设置…」）</strong>
      <ul>
        <li><strong>角色切换</strong>：在「一二」与「布布」间实时交接切换</li>
        <li><strong>无级缩放</strong>：<code>25%</code> – <code>150%</code> 实时调整窗口尺寸，自动夹紧防止越出屏幕</li>
        <li><strong>始终置顶</strong>：一键开关窗口置顶层级</li>
        <li><strong>按键投影</strong>：一键开关立体光柱与浮起键帽投影（默认关闭）</li>
        <li><strong>键鼠方向</strong>：默认「正向」，选择「反向」可将键盘和鼠标转向一二或布布</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <strong>📌 Windows 系统托盘菜单（右键一二头像）</strong>
      <ul>
        <li><strong>设置</strong>：快速唤起独立设置窗口</li>
        <li><strong>隐藏 / 显示桌宠</strong>：随时收起或恢复桌宠画面</li>
        <li><strong>暂停 / 恢复键鼠响应</strong>：临时停止监听键鼠动作</li>
        <li><strong>开启 / 关闭鼠标穿透</strong>：穿透点击下方窗口，办公游戏零遮挡</li>
        <li><strong>重置位置 / 退出</strong>：一键归位主屏右下角，或播放「蹬桌下班」动画后退出</li>
      </ul>
    </td>
  </tr>
</table>

> [!NOTE]
> **本地隐私与配置持久化**：其他窗口获得焦点时，所有键盘与鼠标输入仍由前台应用正常接收，桌宠仅在本机内存中使用动作事件驱动画面动画，不记录也不上传任何输入内容。所有偏好设置与窗口坐标自动保存在 `%APPDATA%\local.yierbubu.app\desktop.json`。

---

<a id="quickstart"></a>

## 🛠️ 本地运行与 Windows 打包安装

前置环境：**Node.js 18+**、**Rust (`cargo`)**（仅桌面端构建需要；纯浏览器预览只需 Node.js）。

```bash
# 1. 安装依赖
npm install

# 2. 启动桌面透明桌宠（Tauri v2 开发模式，默认占用 1420 端口）
npm run tauri:dev

# 或：仅在浏览器中快速预览（与桌面开发模式共用 1420 端口）
npm run dev
```

### 打包 Windows 标准安装程序

```bash
npm run tauri:build
```

构建完成后，会在以下路径生成标准 **NSIS 安装包**：

```text
src-tauri/target/release/bundle/nsis/YIERBUBU_<版本>_x64-setup.exe
```

<details>
<summary>📦 <b>安装、卸载与跨版本覆盖升级说明</b></summary>

<br />

- 安装包会将程序安装至独立目录，自动创建快捷方式，并在 Windows「已安装的应用」中注册标准卸载项。
- 后续版本升级只需更新版本号并重新执行 `npm run tauri:build`，直接运行新版安装程序即可**覆盖升级并完整保留用户配置**（`%APPDATA%\local.yierbubu.app\desktop.json`）。
- 如需校验前端 TypeScript 与 Vite 产物，可单独执行 `npm run build`。

</details>

### 回归检查

首次运行浏览器测试前执行 `npx playwright install chromium`，然后运行 `npm test`。桌面端配置读写可用 `cargo test --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol` 验证，此命令需要先执行 `npm run build`。

---

## 📄 开源协议

本项目基于 [MIT License](./LICENSE) 开源。

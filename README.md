# 武技殊影图开图模拟器

剑网 3 武技殊影图开图收益模拟工具。应用会从 JX3BOX 接口更新物品价格缓存，按选择的区服、殊影图类型和开图数量随机模拟掉落结果，并计算成本、税后收益、盈亏和收益率。

> 本项目是玩家自用工具，与剑网 3、金山游戏、JX3BOX 官方无隶属关系。价格数据来自公开接口，仅供参考，实际交易价格请以游戏内和市场实时情况为准。

## 功能

- 支持武技殊影图·壹至玖及贰·新编，按区服、图的种类和开图数量进行模拟。
- 从 JX3BOX 更新殊影图及掉落物价格，并写入本地缓存。
- 按最低价口径估算总成本、税前总值、交易行手续费、税后收益、盈亏和 ROI。
- 支持缺失价格按 `0` 或按图成本价处理。
- 展示逐次开图明细、聚合结果和历史开图记录。
- 支持启动时检查 GitHub 新版本，下载失败时自动切换线路，可取消下载。
- Windows 桌面应用，基于 Tauri + React + Vite。

## 下载使用

前往 [GitHub Releases](https://github.com/Vintcet/wuji-shadow-box-simulator/releases/latest) 下载最新的 Windows x64 版本。v0.1.2 及以前的版本需要手动升级一次。

推荐下载安装版：

```text
wuji-shadow-box-simulator-<版本号>-x64-setup.exe
```

如果不想安装，可以下载绿色版单文件：

```text
wuji-shadow-box-simulator-<版本号>-x64-portable.exe
```

安装后打开应用：

1. 选择区服。
2. 选择要模拟的武技殊影图。
3. 设置开图数量。
4. 点击 `更新全部价格`，等待价格缓存更新完成。
5. 选择缺失价格处理方式。
6. 点击 `开始开图` 查看模拟结果。

## 应用更新

从 v0.1.3 起，启动时会在后台检查正式版。可以在右下角关闭「启动时检查」，或点击「检查更新」。应用更新与「更新全部价格」相互独立。离线时仍可使用已有的价格缓存。

发现新版后，点击右下角的「更新至 v…」查看更新说明和下载大小。点击「更新并重启」后才会下载和安装。安装版沿用原安装目录。绿色版在原位置替换程序，保留文件名，并将旧程序备份为 `原文件名.exe.旧版本号.wuji-bak`。若需回退，请关闭应用，将备份恢复为原文件名。两种方式都保留价格缓存和历史记录。

应用优先直连 GitHub。直连不可用时，通过 `gh-proxy.com`、`gh-proxy.org`、`ghproxy.net` 三个第三方服务尝试访问公开的 Release 文件。备用线路的可用性取决于当地网络。请求不包含开图记录或价格缓存。程序只接受内置公钥验签通过的清单，并校验更新包大小和 SHA-256。全部线路失败时可以稍后重试，或到上方的发布页手动下载。

## 数据说明

模拟器按开图时持有的整图计算成本和掉落。选「武技殊影图·玖」只抽取第九期的 25 款。已换成捌图时，请选「武技殊影图·捌」，只抽取第八期的 23 款。每期内按等概率模拟，实际概率以游戏为准。

玖图及其掉落的物品 ID、图标 ID 和门派来自 [JX3BOX 物品库](https://node.jx3box.com/api/node/item/search?ids=&keyword=武技殊影图&client=std&per=50)。升级后点击一次 `更新全部价格` 即可查询新增物品的价格。

内置掉落池数据位于：

```text
src/data/loot-pools.json
```

价格缓存保存在应用数据目录中，由应用自动维护。第一次使用或价格过期时，建议先点击 `更新全部价格`。

当前价格估算主要依赖 JX3BOX 公开接口：

- 物品搜索：`node.jx3box.com`
- 价格数据：`next2.jx3box.com`

如果接口不可用、网络异常、物品 ID 缺失或近期没有成交记录，相关物品会显示为无价格。

## 本地开发

环境要求：

- Windows
- Node.js 20+
- pnpm
- Rust stable
- Visual Studio 2022 Build Tools / MSVC
- Tauri v2 所需系统依赖

安装依赖：

```bash
pnpm install
```

启动开发环境：

```bash
pnpm dev
```

只启动前端开发服务：

```bash
pnpm dev:web
```

## 构建

生成 Windows 应用和安装包：

```bash
pnpm build
```

构建完成后，常见产物位置：

```text
src-tauri/target/release/wuji-shadow-box-simulator.exe
src-tauri/target/release/bundle/nsis/武技殊影图开图模拟器_0.1.3_x64-setup.exe
```

只构建前端：

```bash
pnpm build:web
```

## 发布更新（维护者）

1. 同步修改 `package.json`、`src-tauri/Cargo.toml` 和 `src-tauri/tauri.conf.json` 的版本号，更新 `App.tsx` 内的日期与 `release-notes.txt`。使用正式版本号，例如 `0.1.4`。
2. 在 Windows x64 上运行 `pnpm release:prepare`，构建并签名。默认私钥位置为 `%USERPROFILE%\.tauri\wuji-shadow-box-simulator\updater-private.pem`，可用 `WUJI_SIGNING_KEY_PATH` 指定其他路径。普通开发和构建无需私钥。
3. 在 VS 开发者终端运行下列测试，确认生成的清单可由客户端验证，并核对两个包的内容。

```powershell
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml verify_release_bundle -- --ignored
```

4. 提交本次变更并推送代码和对应的 `v<版本号>` 标签。在 GitHub Releases 创建该标签的草稿，上传 `src-tauri/target/release/github/v<版本号>/` 内的三个文件，确认文件名无误后发布为最新正式版。

```text
wuji-shadow-box-simulator-<版本号>-x64-setup.exe
wuji-shadow-box-simulator-<版本号>-x64-portable.exe
wuji-update.json
```

`wuji-update.json` 包含签名的版本号、更新说明及两个包的大小和摘要。客户端从 GitHub Releases 查询版本，在 GitHub API 不可用时尝试 `releases/latest/download/wuji-update.json`。发布后可运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml check_live_github_release -- --ignored --nocapture` 检查在线清单。

请安全备份原有的 Ed25519 私钥，只提交公钥 `src-tauri/updater.pub`。不要把私钥上传到仓库或 Release。丢失私钥后，现有客户端无法验证新密钥签发的更新，需要手动升级到含新公钥的版本。

## 项目结构

```text
src/renderer/        React 前端界面
src/shared/          前后端共享 TypeScript 类型
src/data/            内置掉落池数据
src-tauri/           Tauri/Rust 后端与打包配置
scripts/             数据维护和本地开发脚本
```

## 许可证

MIT License。详见 [LICENSE](LICENSE)。

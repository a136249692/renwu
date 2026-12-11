# 原生 Rust 发布流程

默认发布物是纯 Rust/egui 应用，不再执行前端构建或 Tauri 打包。工作流文件名 `.github/workflows/tauri-build.yml` 为兼容既有仓库设置而保留，实际内容是原生构建。

## 1. 更新版本

主版本位于 `native/Cargo.toml` 的 `package.version`，同时更新 `package.json` 中的包装命令版本。

例如从 1.0.41 升至 1.0.42：

```bash
sed -i 's/version = "1.0.41"/version = "1.0.42"/' native/Cargo.toml
sed -i 's/"version": "1.0.41"/"version": "1.0.42"/' package.json
cargo check --workspace
```

标签必须采用 `vX.Y.Z`，且 `X.Y.Z` 与 native crate 版本完全一致；CI 会在构建前检查。

## 2. 本地验收

```bash
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo build --release -p glass-canvas-native
```

有桌面环境时，再运行真实系统剪贴板测试：

```bash
# Linux 无物理显示器时
xvfb-run -a cargo test --test os_interactions -- --ignored --test-threads=1
```

发布前还应实际启动一次发布二进制，确认任务、思维导图、图片墙和设置窗口可用。

## 3. 提交和推送标签

```bash
git add -A
git commit -m "chore(release): vX.Y.Z - <说明>"
git tag -a vX.Y.Z -m "vX.Y.Z - <说明>"
git push origin main vX.Y.Z
```

标签推送自动触发 Release 工作流。也可在 Actions 中手动运行，并填写同一个标签名。

## 4. CI 产物

`windows-latest` 任务依次执行：

1. 安装 stable Rust/MSVC，校验 crate 与标签版本。
2. 运行全部原生测试。
3. 构建 `glass-canvas-native.exe`。
4. 使用 `native/packaging/windows.nsi` 生成 NSIS 安装包。
5. 使用现有私钥为安装包签名并生成 `latest.json`。
6. 发布到 GitHub Release，再镜像到 CNB 并改写更新下载地址。

每个版本包含三个文件：

```text
TaskManager_X.Y.Z_x64-setup.exe
TaskManager_X.Y.Z_x64-setup.exe.sig
latest.json
```

更新清单的平台键为 `windows-x86_64`，与原生客户端的更新解析逻辑一致。

## 5. 签名配置

继续使用仓库现有 GitHub Secret：

| Secret | 用途 |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | 现有 minisign/rsign 私钥；CI 映射给签名工具的 `TAURI_PRIVATE_KEY` |
| `CNB_TOKEN` | 上传 CNB 镜像，需仓库写入权限 |

密码保持为空。`GITHUB_TOKEN` 由 Actions 自动提供。

虽然签名命令来自 `@tauri-apps/cli`，它只是 CI 中的签名工具，不会被链接进应用，也不会引入 WebView 运行时。

需要轮换密钥时，可临时生成一对新密钥：

```bash
npx --yes @tauri-apps/cli@2.5.0 signer generate --ci --password ""
```

将新公钥写入 `native/src/update.rs` 的 `UPDATE_PUBLIC_KEY`，将新私钥更新到 GitHub Secret。不要提交私钥。

注意：旧客户端只接受旧公钥。轮换公钥后，既有版本无法自动升级到新签名版本，应要求用户手动安装一次。

## 6. 更新行为

原生客户端会：

1. 读取 GitHub 最新版本的 `latest.json`。
2. 比较版本并选择 `windows-x86_64` 资产。
3. 下载安装包到临时目录。
4. 在打开安装包前强制校验 minisign 签名。
5. 启动 NSIS 安装程序；安装程序关闭旧进程、替换程序并重新启动。

签名缺失、签名无效或下载内容被篡改都会阻止自动安装。

## 7. 发布后检查

- GitHub Release 存在上述三个文件，且均非空。
- `latest.json` 的版本、标签和安装包文件名一致。
- 镜像完成后，清单 URL 指向 `cnb.cool/shiyishi-2026/surenwu`。
- CNB 同样存在三个文件，匿名下载可用。
- 从上一版本实际执行一次自动更新，确认签名校验和安装程序均成功。
- 升级后确认任务、导图、图片和配置仍在原数据目录中。

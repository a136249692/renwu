# 玻光画布（Task Manager）

一款本地桌面任务管理应用。当前默认版本使用 **Rust + eframe/egui** 实现原生 GUI，不依赖 JavaScript、HTML、WebView 或浏览器运行时。

## 核心功能

### 任务与速记

- 任务夹新建、重命名、删除、默认任务夹和顺序管理。
- 待完成、待确认、已完成三阶段，支持按钮和拖拽切换。
- 自由画布、靠左对齐、位置持久化、编辑历史和日历日期。
- 多行粘贴拆分、跨任务夹移动、完成区排序和滚动位置恢复。
- 独立速记夹、标题与正文、搜索、画布/列表视图及跨类型转换。

### 思维导图

- 多导图管理、节点多行编辑、拖拽、四向端口连线和删除。
- 多选、分组、解散、网格整理、缩放、平移和适应画布。
- 节点图片、多图灯箱、缩略图切换、复制/剪切/粘贴。
- 带文字和图片的完整思维块复制，统一节点字号。

### 图片墙

- 图片夹管理、上传、拖入、剪贴板导入、自由摆放和缩放。
- 多选、六向对齐、横向/纵向整理、分组和大组容器。
- PNG 组合与快照拆分，保留原始图片、标题、位置和层级。
- 分组放映、跨组切换、缩放和平移。
- 图片夹笔记自动保存，兼容旧版加粗、斜体、下划线和列表格式。
- 图片墙与思维导图之间的应用内图片复制和剪切。

### 数据与更新

- SQLite 本地持久化，沿用既有 `com.taskmanager.app` 数据目录。
- 数据库、图片和配置完整 ZIP 备份；恢复后立即重新加载，无需重启。
- 自动检查更新，下载后强制进行 minisign 签名校验。
- `GLASS_CANVAS_DATA_DIR` 可指定独立数据目录，便于测试或便携运行。

## 构建与运行

要求 Rust stable；crate 声明的最低版本为 Rust 1.85。Windows 使用 MSVC 工具链。

```bash
# 开发运行
cargo run -p glass-canvas-native

# 全量自动化测试
cargo test --workspace --all-targets

# 发布构建
cargo build --release -p glass-canvas-native
```

也可使用 npm 脚本作为命令包装；这些命令仍然只启动 Rust 原生应用：

```bash
npm run dev
npm test
npm run build
```

Linux 需要 eframe/winit 使用的桌面库。Debian/Ubuntu 的无头测试环境至少需要 `xvfb`、`xdotool`、`libxkbcommon-x11-0` 和 `libxcb-xkb1`。

## 测试

测试使用真实 SQLite、临时数据目录和 `egui_kittest` 控件树，覆盖任务、速记、思维导图、图片墙、设置、备份恢复、更新签名及跨模块剪贴板。

```bash
# 普通测试无需桌面环境
cargo test --workspace --all-targets

# 显式验收真实系统文字和图片剪贴板（Linux 示例）
xvfb-run -a cargo test --test os_interactions -- --ignored --test-threads=1
```

操作系统的原生文件选择对话框由 `rfd` 提供；其文件读写和导入逻辑由独立测试覆盖。

## 项目结构

```text
task-manager/
├─ Cargo.toml                 # Rust workspace
├─ native/
│  ├─ src/main.rs             # 原生窗口入口
│  ├─ src/app.rs              # 应用外壳、设置、恢复和更新窗口
│  ├─ src/tasks.rs            # 任务与速记
│  ├─ src/mindmap.rs          # 思维导图
│  ├─ src/images.rs           # 图片墙
│  ├─ src/store.rs            # SQLite 与文件存储协调
│  ├─ src/db.rs               # 数据库模型与迁移
│  ├─ src/backup.rs           # ZIP 备份与恢复
│  ├─ tests/                  # 真实控件级和系统交互验收
│  └─ packaging/windows.nsi   # Windows 安装包
└─ .github/workflows/         # 原生构建、签名与发布
```

仓库只包含 Rust 原生实现，不再保留 Web 前端或 Tauri 外壳。

## 快捷键

| 快捷键 | 作用 |
|---|---|
| `Ctrl/Cmd+Q` | 新建速记 |
| `Ctrl/Cmd+Enter` | 保存任务编辑 |
| `Ctrl/Cmd+C` | 复制任务或选中图片 |
| `Ctrl/Cmd+X` | 剪切选中图片 |
| `Ctrl/Cmd+V` | 粘贴到当前画布或选中节点 |
| `Ctrl/Cmd+Shift+C/V` | 复制/粘贴思维块 |
| `Ctrl/Cmd+M` | 组合选中图片为 PNG |
| `Ctrl/Cmd+Z` | 拆分组合图片 |
| `Ctrl/Cmd+Shift+G/U` | 图片分组/解散 |
| `Delete` | 删除选中内容 |

## 发布

推送 `vX.Y.Z` 标签会触发原生 Windows 构建、NSIS 安装包生成、minisign 签名、`latest.json` 更新清单以及 GitHub/CNB 发布。详细步骤见 [RELEASE_GUIDE.md](./RELEASE_GUIDE.md)。

## 许可

MIT License。

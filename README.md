# FileDog

FileDog 是一个跨平台、本地优先的桌面文件搜索工具，目标很直接：

**比系统自带搜索更快、更稳、更简单。**

当前仓库已经提供可运行的 MVP，重点放在文件名搜索，不做大而全，不依赖 AI。

## 项目定位
- 面向开发者、设计师、重度文件使用者
- 解决系统搜索慢、结果不稳定、操作路径长的问题
- 第一版只做本地文件名搜索主链路，不做内容搜索平台

## 当前能力
- 手动添加索引根目录
- 基于 SQLite 的本地索引
- 文件名模糊搜索
- 按扩展名筛选
- 按索引根目录筛选
- 打开文件
- 打开所在目录
- 排除规则管理
- 重建索引
- 文件变更监听自动更新
- Windows 安装包构建

## 技术栈
- Tauri 2
- React 19 + TypeScript
- Rust
- SQLite
- Zustand
- Tailwind CSS

## 目录说明
- `src/`: React 前端
- `src-tauri/src/`: Rust 后端与桌面命令
- `docs/TESTING.md`: 详细测试说明
- `.runtime/filedog/`: 运行期数据库和日志目录

## 运行期文件位置
为了便于开发和排查，程序运行时产生的文件全部固定保存在项目目录内：

- 数据库：`.runtime/filedog/filedog.sqlite3`
- 日志：`.runtime/filedog/logs/`

不会再写入系统用户目录。

## 开发环境要求
在 Windows 本机开发时，建议先确认以下工具可用：

- Node.js 24+
- npm 11+
- Rust stable
- WebView2 Runtime

## 本地启动
```bash
npm install
npm run tauri:dev
```

## 构建发布包
```bash
npm run tauri:build
```

构建产物默认位于：
- `src-tauri/target/release/bundle/msi/`
- `src-tauri/target/release/bundle/nsis/`

## 自动测试
```bash
cd src-tauri
cargo test
cargo check
cd ..
npm run build
npm run tauri:build
```

更完整的测试步骤请看：
[docs/TESTING.md](docs/TESTING.md)

## 当前版本边界
当前版本明确不做：
- AI 搜索
- 自然语言搜索
- OCR
- PDF / Office 内容解析
- 云同步
- 账号体系
- 插件系统
- Web 版
- 移动端

## 路线图
- `v0.1`: 文件名搜索 MVP
- `v0.2`: 稳定性和体验补强
- `v1.0`: 可发布可推荐使用的本地桌面搜索工具

## 开源原则
- 先做小而强的 MVP
- 优先真实落地，不做技术炫技
- 优先性能稳定性，不追求功能堆叠


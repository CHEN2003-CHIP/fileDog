# FileDog 测试说明

本文档分为两部分：
- 自动测试：适合每次改代码后执行
- 手动测试：适合发布前逐项验收

本文尽量按“不会 Rust 也能照着做”的方式写。

---

## 1. 测试前准备

### 1.1 打开项目目录
在 PowerShell 中进入项目根目录：

```powershell
cd "E:\Pycharm Project\FileDog"
```

### 1.2 确认依赖已经安装
首次测试前执行：

```powershell
npm install
```

如果你之前已经执行过，并且 `node_modules` 已存在，可以跳过。

### 1.3 运行期文件目录说明
程序运行时的数据库、日志都应该只出现在项目目录下：

- `E:\Pycharm Project\FileDog\.runtime\filedog\filedog.sqlite3`
- `E:\Pycharm Project\FileDog\.runtime\filedog\logs\`

测试过程中，如果你发现数据库或日志跑到了用户目录、桌面、文档目录，说明不符合要求。

---

## 2. 自动测试

自动测试用于验证：
- Rust 核心逻辑是否正常
- 前端是否能正常打包
- 桌面应用是否能正常构建安装包

### 2.1 Rust 单元测试
在项目根目录执行：

```powershell
cd "E:\Pycharm Project\FileDog\src-tauri"
cargo test
```

预期结果：
- 命令执行成功
- 看到 `test result: ok`
- 没有失败用例

当前主要验证内容：
- 路径归一化
- 排除规则判断
- 根目录归属判断
- 查询归一化
- 模糊匹配和排序逻辑

### 2.2 Rust 编译检查
仍在 `src-tauri` 目录执行：

```powershell
cargo check
```

预期结果：
- 命令成功结束
- 没有 `error:` 报错

说明：
- 这个命令不会生成最终安装包
- 它主要用于快速检查 Rust 代码能否编译通过

### 2.3 前端构建测试
回到项目根目录执行：

```powershell
cd "E:\Pycharm Project\FileDog"
npm run build
```

预期结果：
- 成功生成 `dist/` 目录
- 没有 TypeScript 报错
- 没有 Vite 构建失败

### 2.4 桌面应用完整构建测试
在项目根目录执行：

```powershell
npm run tauri:build
```

预期结果：
- 构建成功结束
- 生成以下安装包之一或全部：
  - `src-tauri\target\release\bundle\msi\FileDog_0.1.0_x64_en-US.msi`
  - `src-tauri\target\release\bundle\nsis\FileDog_0.1.0_x64-setup.exe`

说明：
- 这个命令最接近真实发布流程
- 发布前至少要跑一次

### 2.5 自动测试推荐执行顺序
如果你只想按顺序复制执行，直接用下面这一组：

```powershell
cd "E:\Pycharm Project\FileDog\src-tauri"
cargo test
cargo check
cd "E:\Pycharm Project\FileDog"
npm run build
npm run tauri:build
```

---

## 3. 手动测试

手动测试用于验证真实使用体验是否正常。

### 3.1 启动应用
在项目根目录执行：

```powershell
npm run tauri:dev
```

预期结果：
- 能打开 FileDog 窗口
- 首页默认显示 Search 页面
- 可以切换到 Settings 页面
- 没有明显报错弹窗

### 3.2 检查运行期文件是否只写入项目目录
应用启动后，检查以下目录是否存在：

- `E:\Pycharm Project\FileDog\.runtime\filedog\`
- `E:\Pycharm Project\FileDog\.runtime\filedog\logs\`

检查以下文件是否出现：

- `E:\Pycharm Project\FileDog\.runtime\filedog\filedog.sqlite3`
- 日志文件，例如 `filedog.log`

同时确认以下位置没有新增 FileDog 数据：
- 用户桌面
- 文档目录
- `%APPDATA%`
- `%LOCALAPPDATA%`

### 3.3 添加索引根目录
进入 `Settings` 页面，新增一个测试目录，例如：

```text
E:\Pycharm Project\FileDog
```

预期结果：
- 点击 `Add` 后目录出现在 `Indexed roots`
- 首页状态栏中的 `Roots` 数量增加
- `Indexed files` 数量明显增长
- 没有卡死或闪退

### 3.4 文件名搜索
回到 `Search` 页面，分别测试以下关键词：

- `readme`
- `app`
- `db`
- `json`

预期结果：
- 能返回匹配文件
- 输入同样的关键词，结果顺序基本稳定
- 前缀命中的文件通常排在更前面

### 3.5 扩展名筛选
在 `Filter by extension` 中依次选择：

- `.ts`
- `.tsx`
- `.json`
- `All types`

预期结果：
- 切换后结果列表随之更新
- 只显示对应扩展名的文件
- 切回 `All types` 后恢复全部结果

### 3.6 根目录筛选
如果你添加了多个索引根目录，在 `Filter by root` 中切换不同目录。

预期结果：
- 结果只来自被选中的根目录
- 切回 `All indexed roots` 后恢复全部结果

### 3.7 打开文件
在结果列表中找到一个普通文件：
- 双击该行

预期结果：
- 文件被系统默认程序打开
- 应用本身不崩溃

### 3.8 打开所在目录
在结果列表中找到一个文件：
- 单击该行

预期结果：
- 文件所在目录被打开
- 如果系统资源管理器打开失败，应用至少不能崩溃

### 3.9 排除规则测试
进入 `Settings` 页面，在 `Exclude rules` 中添加一个子目录，例如：

```text
E:\Pycharm Project\FileDog\src-tauri\target
```

预期结果：
- 添加成功后，该目录下的结果不再出现在搜索中
- 状态栏文件数可能下降
- 不会影响其他正常目录的搜索

然后删除这条排除规则。

预期结果：
- 删除后重新索引
- 被排除目录中的文件可以再次被搜索到

### 3.10 重建索引
在 `Settings` 页面点击 `Rebuild index`。

预期结果：
- 可以正常触发重建
- 重建后仍能搜索到之前的文件
- 不会出现索引彻底丢失且无法恢复的情况

### 3.11 watcher 增量更新测试
保持应用运行，不关闭。

#### 新增文件
在已索引目录下新建文件，例如：

```text
E:\Pycharm Project\FileDog\temp-watch-test.txt
```

预期结果：
- 等待几秒后，搜索 `temp-watch-test`
- 能搜到该文件

#### 修改文件名
把它重命名为：

```text
temp-watch-test-2.txt
```

预期结果：
- 搜索旧名字时找不到
- 搜索新名字时能找到

#### 删除文件
删除该文件。

预期结果：
- 几秒后搜索结果消失

### 3.12 异常目录测试
新增一个不存在的目录作为根目录，例如：

```text
E:\this-folder-does-not-exist
```

预期结果：
- 应用不应闪退
- 即使目录无效，也不能把数据库写坏
- 设置页和首页仍可正常操作

### 3.13 大目录体验测试
如果你本机有一个文件很多的目录，例如代码仓库目录、照片目录、文档目录，可以把它加入索引。

重点观察：
- 添加根目录后是否明显卡顿
- 搜索时是否在可接受时间内返回
- 页面能否正常滚动和操作
- 重建索引是否仍可完成

---

## 4. 发布前验收清单

发布前，建议你逐条确认下面这些点：

- `cargo test` 通过
- `cargo check` 通过
- `npm run build` 通过
- `npm run tauri:build` 通过
- 安装包可生成
- 应用能启动
- 能添加根目录
- 能搜索文件名
- 能打开文件
- 能打开所在目录
- 排除规则生效
- 重建索引生效
- watcher 对新增、改名、删除都有效
- 运行时数据库和日志只出现在项目目录 `.runtime/filedog/`

---

## 5. 常见问题排查

### 5.1 `cargo` 命令找不到
说明 Rust 没有加入环境变量。

可先执行：

```powershell
$env:PATH="$env:USERPROFILE\.cargo\bin;$env:PATH"
```

然后再执行：

```powershell
cargo test
```

### 5.2 `npm run tauri:build` 失败
优先检查：
- Node 是否安装
- Rust 是否安装
- WebView2 是否可用
- 图标文件是否还在 `src-tauri\icons\`

### 5.3 应用能启动但搜索不到文件
优先检查：
- 是否已经添加索引根目录
- 索引目录是否真实存在
- 是否被排除规则误伤
- 是否刚重建索引还没完成

### 5.4 日志和数据库位置不对
当前正确位置必须是：

- `E:\Pycharm Project\FileDog\.runtime\filedog\filedog.sqlite3`
- `E:\Pycharm Project\FileDog\.runtime\filedog\logs\`

如果你在别的目录看到 FileDog 的数据库或日志，需要回退并检查运行目录解析逻辑。


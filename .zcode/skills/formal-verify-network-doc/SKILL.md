---
name: formal-verify-network-doc
description: 验证路网文件编辑器（NetworkDoc）的「读写不动点」性质：读入成功的路网写回后再读必须结构相同、二次保存逐字节不变、且一定能保存。改动 src/network_doc.rs、路网 XML 解析/写出、base64 包装或 GUI 保存路径时使用。
disable-model-invocation: false
---

# 形式化验证：路网文件读写不动点

## 1. 它验证什么（先看这两句）

- **R1/R2 读写不动点**：任何被 `NetworkDoc::from_text` 接受的文本，`d1.encode()` 的输出必须能被重新读成与 `d1` 完全相同的树（R1），且再 `encode()` 一次逐字节不变（R2）。
  危害：文件每保存一次就悄悄变形/丢注释，用户的项目文件在反复编辑中损坏。
- **R3 接受即可保存**：被读入接受、且不含「可编辑属性中刻意宽容的 C0 控制字符」的文本，`save_to` 必须成功。
  危害：读侧接受但写侧拒绝 = 「能打开、永远存不了」死锁（ADR-21 / TD-250 的读侧分层就是为消灭它）。

R3 的红不是理论风险——本检查已用公开 API 复现，见 §5 的 F1。

## 2. 什么时候必须跑

改动命中以下任一文件/行为，就要跑一遍：

| 文件 | 覆盖的代码 |
|---|---|
| `src/network_doc.rs` | `from_text` / `from_file`、`parse_document`、`element_from_start`、`attach_element`、`to_xml`、`encode`、`write_element`、`write_inline`、`write_open_tag`、`escape_text`、`escape_attr`、`illegal_non_editable_char_location`、`illegal_xml_char_location`、`illegal_xml_structure_location`、`save_to`（内容守卫部分） |
| `src/network.rs` | `decode_network_text`（明文/BOM/base64 嗅探）、`base64_util::encode` |
| GUI 侧调用 `NetworkDoc` 的保存/预览链（`gui/`） | 只验证 API 契约；GUI 接线本身不在范围内 |

不涉及这些文件的改动不必跑（例如协议层、仿真内核）。

## 3. 怎么跑

仓库根目录（Windows / Git Bash 均可）：

```bash
# 默认口径：R1/R2 + 生成文档的 R3。4 条用例中 3 条，release 下 < 1 s。
cargo test --release --test network_doc_fixed_point

# 全口径：额外跑 #[ignore] 的 R3 对抗样例（当前承载 F1，预期为红）
cargo test --release --test network_doc_fixed_point -- --include-ignored --nocapture
```

`cargo test --release --locked`（`tools/gate.py` 的 tests 段）只会跑前 3 条，`#[ignore]` 的那条不进默认门禁——这是刻意的：仓库基线不能被一条已知发现常红卡住。

## 4. 怎么读结果

- **默认 3 条全绿** = R1/R2 与生成文档的 R3 都成立。
- **`--include-ignored` 只有 `savability_adversarial_is_red_on_known_finding` 红** = 命中 F1（§5），不是新问题。
- **其他任何红** = 真回归。失败信息里带完整输入文本、首次解析的根、写回产物；按这三段定位：
  1. 输入是不是读侧本来就该拒的（`from_text` 返回 `Err` 的输入不会出现在失败里）；
  2. 失败是 R1/R2 还是 R3；
  3. 写回产物与首次根的差异就是「编辑器会怎么改用户文件」。
- **覆盖率断言失败**（`读侧接受率过低` 或 `对抗样例几乎全被拒`）= 文法或读侧行为漂移，先修检查再下结论——不能把「样例全被拒」当成通过。
- **区分真 bug 与建模错误**：本检查是**有限文法穷举**，不是全 XML。若新增失败输入的合法性依赖文法外的东西，先判断它是否落在「读侧应接受」的域内；域判错了就改文法（并说明理由），域判对了就是代码缺陷。**不允许为了让检查变绿而删除反例或放宽性质。**

## 5. 已知发现 F1（`#[ignore]` 用例承载）

**现象**：注释含 `--` 或以 `-` 结尾的路网，`from_text` 接受，`save_to` 永远拒绝。

**反例**（两种都实测红）：

```text
<root><!-- a -- b --></root>   → 路网含 XML 结构不合法内容（<root> 注释含 `--`）
<root><!-- a ---></root>       → 路网含 XML 结构不合法内容（<root> 注释以 `-` 结尾）
```

**为什么是死锁**：注释在编辑器里没有修改入口（`NetworkEditModel` 只改表格字段）。读侧只拒了**非法字符**（`illegal_non_editable_char_location`），结构面守卫（`illegal_xml_structure_location`，TD-254 / `ff3c02a`）只加在写侧 ⇒ 用户能打开、怎么改都存不了。这正是 TD-250 读侧分层要消灭的形态，只是换了触发面。

**注意**：这两段文件本身不是 well-formed XML（规格禁止注释内出现 `--`），原版 Java 能否装载未在本检查范围内验证。修复方向是把结构面检查补到读侧（不可编辑节点），而不是删写侧守卫——**改产品代码前先问用户**。

## 6. 检查能失败的证据（变异实验）

在 `src/network_doc.rs` 的 `write_inline` 注释臂把 `out.push_str(text)` 改成 `out.push_str(text.trim())`（一次单行变异），`cargo test --release --test network_doc_fixed_point` 立刻红：

```text
[generated / pair <!-- c --> + <![CDATA[]]>] R1 失败：写回再读与首次解析不同
首次根=... Comment(" c ") ...   再读根=... Comment("c") ...
```

已还原（`git diff --exit-code -- src/network_doc.rs` 退出 0，mtime 已刷新）。任何改动写出/解析逻辑的提交都应重跑此变异思路：**先确认检查会红，再相信它绿**。

## 7. 覆盖记录与同步锚点

- 检查文件：`tests/network_doc_fixed_point.rs`（4 条用例；生成文档 2548 例 + 对抗样例 31 例）。
- 覆盖：§2 表内 `src/network_doc.rs` 与 `src/network.rs` 的读写路径。
- **最后确认与代码一致的提交：`4d521f5`**（本检查在此提交下跑绿 R1/R2 与生成文档 R3；`f2adc48..4d521f5` 的提交未触碰 `src/network_doc.rs` / `src/network.rs`）。
- 漂移判据：

  ```bash
  git diff --stat 4d521f5 -- src/network_doc.rs src/network.rs
  ```

  有输出 ⇒ 被验证的代码已变，**重跑本检查**；确认新代码仍满足性质后，把上面的提交号前移到你的 HEAD，并在同一提交里说明「覆盖未变/文法已扩」。不要把同步锚点前移到你没跑过检查的提交。

## 8. 不在范围内

- `save_to` 的原子写盘语义（临时文件 + rename、失败清理）——由 `network_doc` 既有单测与 GUI 侧负责，不在本性质内。
- `NetworkEditModel` 字段级编辑的正确性、GUI 交互、`validate_saved_network`。
- 全部 XML 文法（只到 §1 所述有限文法；DTD、实体声明、非 UTF-8 编码、超深嵌套不在其中）。
- 跨引擎/原版一致性：本检查只断言编辑器自身自洽，不判断原版 Java 对同一文件的行为。

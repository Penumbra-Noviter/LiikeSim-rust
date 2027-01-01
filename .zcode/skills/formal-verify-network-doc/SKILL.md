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

R3 的红不是理论风险——本检查用公开 API 复现过真实死锁（§5 的 F1：注释含 `--` 读侧接受、写侧永远拒绝）。该缺陷已在 2027-01-01 批次 372 / T-1314 修复（补上读侧拒绝），四条用例现在全部进默认门禁。

## 2. 什么时候必须跑

改动命中以下任一文件/行为，就要跑一遍：

| 文件 | 覆盖的代码 |
|---|---|
| `src/network_doc.rs` | `from_text` / `from_file`、`parse_document`、`element_from_start`、`attach_element`、`to_xml`、`encode`、`write_element`、`write_inline`、`write_open_tag`、`escape_text`、`escape_attr`、`illegal_non_editable_char_location`、`unrepresentable_comment_location`、`illegal_xml_char_location`、`illegal_xml_structure_location`、`save_to`（内容守卫部分） |
| `src/network.rs` | `decode_network_text`（明文/BOM/base64 嗅探）、`base64_util::encode` |
| GUI 侧调用 `NetworkDoc` 的保存/预览链（`gui/`） | 只验证 API 契约；GUI 接线本身不在范围内 |

不涉及这些文件的改动不必跑（例如协议层、仿真内核）。

## 3. 怎么跑

仓库根目录（Windows / Git Bash 均可）：

```bash
# 全部 4 条用例（R1/R2 + 生成文档 R3 + 对抗样例 R3），release 下 < 1 s。
cargo test --release --test network_doc_fixed_point -- --nocapture
```

`cargo test --release --locked`（`tools/gate.py` 的 tests 段）会跑全部 4 条——F1 修复后不再有 `#[ignore]` 用例。

## 4. 怎么读结果

- **4 条全绿** = R1/R2 与两条 R3 面都成立。
- **任何红** = 真回归。失败信息里带完整输入文本、首次解析的根、写回产物；按这三段定位：
  1. 输入是不是读侧本来就该拒的（`from_text` 返回 `Err` 的输入不会出现在失败里）；
  2. 失败是 R1/R2 还是 R3；
  3. 写回产物与首次根的差异就是「编辑器会怎么改用户文件」。
- **覆盖率断言失败**（`读侧接受率过低` 或 `对抗样例几乎全被拒`）= 文法或读侧行为漂移，先修检查再下结论——不能把「样例全被拒」当成通过。
- **区分真 bug 与建模错误**：本检查是**有限文法穷举**，不是全 XML。若新增失败输入的合法性依赖文法外的东西，先判断它是否落在「读侧应接受」的域内；域判错了就改文法（并说明理由），域判对了就是代码缺陷。**不允许为了让检查变绿而删除反例或放宽性质。**

## 5. 已修复的 F1（历史记录，2027-01-01 批次 372 / T-1314）

**现象（修复前）**：注释含 `--` 或以 `-` 结尾的路网，`from_text` 接受，`save_to` 永远拒绝。

**反例**：

```text
<root><!-- a -- b --></root>   → 路网含 XML 结构不合法内容（<root> 注释含 `--`）
<root><!-- a ---></root>       → 路网含 XML 结构不合法内容（<root> 注释以 `-` 结尾）
```

**为什么是死锁**：注释在编辑器里没有修改入口（`NetworkEditModel` 只改表格字段）。读侧只拒了**非法字符**（`illegal_non_editable_char_location`），结构面守卫（`illegal_xml_structure_location`，TD-254 / `ff3c02a`）只加在写侧 ⇒ 用户能打开、怎么改都存不了。

**修法**：把结构面检查补到读侧——`unrepresentable_comment_location` 在 `from_text` 里拒掉这两类注释（错误串点名元素与原因），写侧守卫原样保留作防御纵深。反例现在连读都失败，R3 因此在对抗样例上转绿（`adversarial_documents_are_always_savable`）。没有选「写侧转义/改写注释」这条路：那会静默改用户文件内容。

**回归**：`src/network_doc.rs::tests::parse_rejects_comments_that_cannot_be_written_back` 钉住两类的读侧拒绝与合法注释的放行。

## 6. 检查能失败的证据（变异实验）

在 `src/network_doc.rs` 的 `write_inline` 注释臂把 `out.push_str(text)` 改成 `out.push_str(text.trim())`（一次单行变异），本检查立刻红（R1 失败：`Comment(" c ")` 再读变 `Comment("c")`）。改动写出/解析逻辑的提交都应重跑此变异思路：**先确认检查会红，再相信它绿**。

## 7. 覆盖记录与同步锚点

- 检查文件：`tests/network_doc_fixed_point.rs`（4 条用例；生成文档 2548 例 + 对抗样例 31 例）。
- 覆盖：§2 表内 `src/network_doc.rs` 与 `src/network.rs` 的读写路径。
- **最后确认与代码一致的提交：`8cfd474`**（本检查在此提交下跑绿 R1/R2 与生成文档 R3；`4d521f5..8cfd474` 的提交触碰了 `src/network.rs`（route 装载期校验等），2027-01-01 重跑通过、覆盖未变）。
- 漂移判据：

  ```bash
  git diff --stat 8cfd474 -- src/network_doc.rs src/network.rs
  ```

  有输出 ⇒ 被验证的代码已变，**重跑本检查**；确认新代码仍满足性质后，把上面的提交号前移到你的 HEAD，并在同一提交里说明「覆盖未变/文法已扩」。不要把同步锚点前移到你没跑过检查的提交。

## 8. 不在范围内

- `save_to` 的原子写盘语义（临时文件 + rename、失败清理）——由 `network_doc` 既有单测与 GUI 侧负责，不在本性质内。
- `NetworkEditModel` 字段级编辑的正确性、GUI 交互、`validate_saved_network`。
- 全部 XML 文法（只到 §1 所述有限文法；DTD、实体声明、非 UTF-8 编码、超深嵌套不在其中）。
- 跨引擎/原版一致性：本检查只断言编辑器自身自洽，不判断原版 Java 对同一文件的行为。

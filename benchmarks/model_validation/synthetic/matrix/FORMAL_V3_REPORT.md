# `signalized_intersection` v3 formal 矩阵

- 预注册：`benchmarks/model_validation/synthetic/v3/`
- 基线提交：`8021a12bbf1e7d9dec3bc448d3d75fc01f4356ee`
- 运行：2026-12-30T03:49:04Z → 2026-12-30T03:56:04Z
- 会话：Rust 2 + Java `r1..r5` 共 12 个
- 结果：**supported**，输入前后一致，封签离线复核通过

| 重复 | Java baseline entered | Java control entered | baseline OD | control OD | 完整性/行为 |
|---|---:|---:|---|---|---|
| r1 | 94 | 78 | 47/47 | 38/40 | PASS |
| r2 | 93 | 87 | 49/44 | 47/40 | PASS |
| r3 | 97 | 81 | 42/55 | 48/33 | PASS |
| r4 | 94 | 62 | 51/43 | 28/34 | PASS |
| r5 | 87 | 87 | 52/35 | 41/46 | PASS |

Rust 两臂均为 99/99/0，OD 为 1→2=48、3→4=51。Java 五次重复均期末清空，实际进入量为 baseline 87–97、control 62–87。每个重复的控制窗东西向穿越均为 0，东西均速下降并出现静止样本，南北服务和恢复窗均有记录。所有 12 个会话的事件回执、相位观察、车辆账本和输入指纹通过，五个 Java 重复逐组判定均通过。

`supported` 只表示固定高需求网络、20 s 两相位和 t=100/200 s 控制时序下的结构与控制响应方向一致，不表示两引擎数值等价，也不外推 highM 七项轨迹验收带。

复核命令：

```text
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v3_formal
```

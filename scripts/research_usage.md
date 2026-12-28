# LiikeSim 研究包 · Windows x64

解压完整目录，安装 Python 3.12 并确保 python 可用。无需源码、Cargo、Java 和训练程序。GUI 可通过 LIIKESIM_GUI_PYTHON 指定解释器路径。运行包内实验时请取消外部 LIIKESIM_EXPERIMENT_ROOT 设置。

双击 liikesim-gui.exe，打开「实验任务」，选 ramp_merging 和 v4，使用新目录并点击「新建并运行」。v2、v3 用于历史配置对照。实验固定使用自带的匝道合流路网、低需求、108 km/h 和默认种子，独立于画布路网。默认端口 7200，冲突时可更改。归档目录可整体搬移。

在本目录打开终端也可执行

~~~powershell
python -B -m benchmarks.experiments.research run "D:\results\attempt-1" --profile v4
python -B -m benchmarks.experiments.research check "D:\results\attempt-1"
python -B -m benchmarks.experiments.research recompute "D:\results\attempt-1"
~~~

将示例路径换成可写的新目录。失败记录保留，重试请换目录。成功后查看 data/report.md 和 data/metrics_by_run.csv。单次运行的 status 为 valid 表示观察成功，正式矩阵判定 invalid 属预期。单次结果不能证明策略收益或跨引擎一致性。

粘贴旧目录后，「读取并严格校验」核对程序、输入摘要、记录、报告并复算指标。「离线复算」可在归档程序缺失时核对样本和指标。两者均不执行归档中的程序。请保留完整归档和对应版本研究包，文件摘要无法证明来源可信。highM 训练、历史动态响应 v2 复算和正式跨引擎实验请使用完整开发工作区。

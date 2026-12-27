# MiConnect 本机内存实测

[返回首页](../README.md) · [下载逐次采样 CSV](benchmarks/miconnect.csv)

在一台 Windows 11 电脑（系统构建号 26300）上，对已经启动的 MiConnect v0.1.0 连续观察一分钟。每 5 秒采样一次，含起止时刻共 13 次。后台总占用的中位数为 **111.05 MiB**。

| 采样状态 | 样本数 | 主程序与助手中位数 | 互联服务中位数 | 相关子进程中位数 | 总占用中位数 | 总占用范围 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 未检测到主窗口 | 7 | 28.29 MiB | 32.17 MiB | 50.57 MiB | **111.05 MiB** | 110.99～111.12 MiB |
| 检测到主窗口 | 6 | 28.95 MiB | 32.18 MiB | 50.59 MiB | **111.72 MiB** | 111.53～115.80 MiB |

## 统计口径

- 第 4～10 次采样时，两个 MiConnect 进程的主窗口句柄均为零，归入后台样本。其他采样单列。窗口状态不能说明当时是否正在传输文件。
- 主程序和管理员助手各运行一个 `MiConnect.exe` 进程。计入总量的后台服务为 `XiaomiService`、`MAFSvr`、`micont_service`、`DistributedService`、`handoff_service` 和 `dist_service`，采样期间均在运行。
- 相关子进程包括 XiaomiHost、MiSmartShareHost 和 MiPCAudio，其中一次还检测到 MiSmartShareDevice。按进程 ID 去重后每次共计 11～12 个进程。
- 使用 Windows 性能计数器的私有工作集（WorkingSetPrivate）。CSV 内存列以字节为单位，1 MiB 等于 1,048,576 字节。每次先求整组总量，再按窗口状态取中位数，各列中位数之和可能与整组中位数略有差异。
- 本次结果仅反映这台电脑在采样期间的内存占用，不包含共享内存、显存或独立运行的账号服务。没有测量启动峰值或长时间运行的上限。

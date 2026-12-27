# v0.8.0 · 检查更新的实际体验

## 网络不可用时

同一台 Linux x86_64 机器，空的 Rime 目录，万象标准版，HTTP 代理指向拒绝连接的本机端口。下图为真实 NSH / GTK 窗口，1040 × 760。

| v0.7.0 | v0.8.0 |
| --- | --- |
| ![旧版：顶部和三行都能触发整轮检查](before.png) | ![新版：概览汇总 3 项失败，提供一次重查和直达网络设置](after.png) |

## 慢响应时

本机代理只先返回一个 503，另外两项延迟 8 秒。计数来自实际返回的结果，不是按时间估算。此时可以切换页面，也可以只停止这轮检查。下图使用深色和减少动态效果设置。

![万象检查中：一项失败，两项仍在等待](partial.png)

## 可复现基准

两版都以调试构建执行 `snout status --json`，每次启动一个新进程，测量到进程退出的墙钟时间。五次结果：

| 版本 | 耗时（秒）| 中位数 |
| --- | --- | ---: |
| v0.7.0 | 18.166、18.184、18.128、18.115、18.115 | 18.128 s |
| v0.8.0 | 0.092、0.043、0.044、0.044、0.044 | 0.044 s |

两版均退出 `1`，JSON 逐字节相同，三个组件均为 `check_failed`。旧版每项重试前等待 2 秒和 4 秒，串行累积约 18 秒。新版并发检查，**只读查询**对同一来源尝试一次，仍允许用户主动重查。这里约 412 倍的差距来自去掉退避，不代表日常公网、安装或下载速度。实际写入操作保留重试和校验。

在 Linux 空闲的本机拒绝连接端口上复测（将路径替换为两版 CLI 的绝对路径）：

```bash
(
  root=$(mktemp -d) || exit 1
  trap 'rm -rf "$root"' EXIT
  export HOME="$root" XDG_CONFIG_HOME="$root/.config" XDG_CACHE_HOME="$root/.cache" XDG_DATA_HOME="$root/.local/share"
  mkdir -p "$XDG_CONFIG_HOME/snout"
  echo '{"proxy_enabled":true,"proxy_type":"http","proxy_address":"127.0.0.1:1","language":"zh"}' > "$XDG_CONFIG_HOME/snout/config.json"
  for cli in /path/to/v0.7.0/snout /path/to/v0.8.0/snout; do
    for n in 1 2 3 4 5; do
      rc=0; time "$cli" status --json > "$root/result" || rc=$?
      test "$rc" -eq 1 && grep -q 'check_failed' "$root/result" || exit 1
      test -e "$root/ref" || cp "$root/result" "$root/ref"
      cmp "$root/ref" "$root/result" || exit 1
    done
  done
)
```

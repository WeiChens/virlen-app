// Spike 验收：**整条宿主链在 NSH 进程里跑通**（docs/nsh-client/08-host-spike.md）。
//
// 一轮真引擎：脚本化模型（唯一被替换的一层）→ 引擎轮次循环 → 原生工具 `get_current_time`
// → 落 SQLite → 事件经 EventSink → channel → Callback → 这个用例里收到的行。
//
// 它跑在 `nsh test` 的进程里，所以「能跑」同时意味着：core 的依赖图能链进 nshm、
// rusqlite（bundled SQLite）能在 dylib 里打开文件、tokio runtime 能被我们自己的线程驱动。

import { expect, test } from "nsh/test";
import { CoreSpike } from "virlen-nsh-native";

test("引擎在 NSH 进程内跑完一轮：工具执行 + 落库 + 事件回投", async () => {
  // 无头 runner 只授予 `process.dataDir`（且在这里是 null）——传空串，目录/库都由 Rust 侧建
  const spike = new CoreSpike(process.dataDir ?? "");
  const lines: string[] = [];
  spike.onEvent((line) => lines.push(line));

  const raw = await spike.run();
  const out = JSON.parse(raw) as {
    ok: boolean;
    error?: string;
    messageCount: number;
    roles: string[];
    toolCalls: number;
    toolResultHead: string;
    lastAssistantText: string;
    events: Record<string, number>;
    elapsedMs: number;
  };

  // 失败时把引擎侧的错误原样打出来，别只说一句「ok 不是 true」
  if (!out.ok) throw new Error(`spike 失败：${out.error}`);
  console.log("[core-spike]", raw);

  // 用户消息 → 带 toolCalls 的 assistant → tool 结果 → 定稿 assistant
  expect(out.messageCount).toBeGreaterThanOrEqual(3);
  expect(out.roles).toContain("tool");
  expect(out.toolCalls).toBe(1);
  // 工具真的执行了：结果里有时间（不是空串、不是「未实现」）
  expect(out.toolResultHead.length).toBeGreaterThan(0);
  expect(out.lastAssistantText).toContain("已经拿到时间了");
  // 事件确实走完了出口（正文增量至少一条）
  expect(Object.keys(out.events).length).toBeGreaterThan(0);
  expect(lines.length).toBeGreaterThan(0);
});

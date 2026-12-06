// `nsh test` 用 crate 链接的无头 runner 跑本文件。
//
// 三件事：
// 1. 默认落点是**本机模式**（与桌面端一致：一开就是对话），侧栏与标题栏画得出来；
// 2. 诊断页从侧栏进得去，探针的计数与文案在 Rust 里（`ext/virlen-nsh-native/src/probe.rs`），
//    「后台线程的事件回到 TSX」这条通路仍然通 —— 它是 WebRTC 链路的形状；
// 3. 重复点 Start 不会起两条线程。
import { expect, open, test } from "nsh/test";

test("默认是本机模式，诊断页能进去", async () => {
  const app = await open("./App.tsx");
  // 引擎是异步开库的：等侧栏的「新会话」出现（ready 之后才画）
  await app.waitFor("id:host-new-session", { timeout: 30_000 });
  expect(app.texts().join("\n")).toContain("新会话");
  await app.press("诊断");
  await app.waitFor("已收到 0 行", { timeout: 10_000 });
});

test("后台线程的事件回到 TSX", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:host-new-session", { timeout: 30_000 });
  await app.press("诊断");
  await app.press("Start");
  // 5 行 × 120ms；waitFor 等的是回调把 signal 写进去之后的重渲染
  await app.waitFor("已收到 5 行", { timeout: 5_000 });
});

test("重复点按不会起两条线程", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:host-new-session", { timeout: 30_000 });
  await app.press("诊断");
  await app.press("Start");
  await app.press("Start");
  await app.waitFor("已收到 5 行", { timeout: 5_000 });
  // 仍然是 5 行 —— 第二次 start 被 `stop_flag.replace` 挡掉了
  expect(app.texts()).not.toContain("已收到 10 行");
});

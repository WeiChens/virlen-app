// `nsh test` 用 crate 链接的无头 runner 跑本文件。
//
// 两件事一起验：
// 1. 连接页是默认页（M2 之后应用的第一屏）；
// 2. 探针的计数与文案在 Rust 里（`ext/virlen-nsh-native/src/probe.rs`），
//    「后台线程的事件回到 TSX」这条通路仍然通 —— 它是 WebRTC 链路的形状。
import { expect, open, test } from "nsh/test";

test("默认是连接页，诊断页能打开", async () => {
  const app = await open("./App.tsx");
  expect(app.texts()).toContain("未连接");
  await app.press("诊断");
  expect(app.texts()).toContain("已收到 0 行");
});

test("后台线程的事件回到 TSX", async () => {
  const app = await open("./App.tsx");
  await app.press("诊断");
  await app.press("Start");
  // 5 行 × 120ms；waitFor 等的是回调把 signal 写进去之后的重渲染
  await app.waitFor("已收到 5 行", { timeout: 5_000 });
});

test("重复点按不会起两条线程", async () => {
  const app = await open("./App.tsx");
  await app.press("诊断");
  await app.press("Start");
  await app.press("Start");
  await app.waitFor("已收到 5 行", { timeout: 5_000 });
  // 仍然是 5 行 —— 第二次 start 被 `stop_flag.replace` 挡掉了
  expect(app.texts()).not.toContain("已收到 10 行");
});

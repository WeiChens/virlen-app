// `nsh test` 用 crate 链接的无头 runner 跑本文件。
//
// 两件事：默认落点是**本机模式**（与桌面端一致：一开就是对话，侧栏与标题栏画得出来）；
// 关闭按钮藏托盘 / 再次启动召回（P2-10）。
import { expect, open, test } from "nsh/test";

test("默认是本机模式，侧栏与标题栏画得出来", async () => {
  const app = await open("./App.tsx");
  // 引擎是异步开库的：等侧栏的「新会话」出现（ready 之后才画）
  await app.waitFor("id:host-new-session", { timeout: 30_000 });
  expect(app.texts().join("\n")).toContain("新会话");
});

// P2-10：关闭按钮不再直接结束进程，而是藏到托盘；再次启动把窗口叫回来。
// 无头里托盘图标观察不到（`Tray.set` 没有返回值），但那两件事（不退出 / 能回来）就是它的全部。
test("关闭 → 藏到托盘不退出；再次启动 → 窗口回来", async () => {
  const app = await open("./App.tsx", { platform: "windows", width: 1200, height: 800 });
  await app.waitFor("id:host-new-session", { timeout: 30_000 });

  await app.window("main").pressClose();
  // 没有退出，窗口也没关：只是藏起来了（否则进程里就剩一个看不见的窗口）
  expect(app.quit()).toBe(false);
  expect(app.windowIds()).toContain("main");

  // 用户又启动了一次：窗口回到前台并拿到焦点
  await app.reopen();
  expect(app.window("main").state()?.visible).toBe(true);
  expect(app.window("main").state()?.focused).toBe(true);
}, 60_000);

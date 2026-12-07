// M3/M4/M5 验收的 UI 面：两屏真的能画出来、行真的能点、工具卡真的收得住、输入真的能发。
//
// 只验「界面上看得见的事实」：顺序 / 空标题兜底 / 工作中的圆点 / 置顶 / 点进会话页 / 返回 /
// 正文渲染 / 折叠态不泄露输出、展开后才显示 / Enter 发送 / 输入法组合期间不发送 / 离线保留草稿。

import { expect, open, test } from "nsh/test";

test("会话列表：顺序、空标题兜底、工作时间、置顶", async () => {
  const app = await open("./sessions-harness.tsx");
  const texts = app.texts();

  expect(texts).toContain("正在跑的会话");
  // 电脑侧允许空标题：空白行会被当成「列表坏了」
  expect(texts).toContain("未命名会话");
  expect(texts).toContain("置顶");
  // 只有 working 那条有圆点（两条会话里恰有一个工作中）
  expect(app.count("text:●")).toBe(1);
  // 顺序照电脑侧给的：置顶（更旧）在前
  expect(texts.indexOf("未命名会话") < texts.indexOf("正在跑的会话")).toBe(true);
});

test("点一行进会话页，返回回到列表", async () => {
  const app = await open("./sessions-harness.tsx");

  await app.press("text:正在跑的会话");
  expect(app.texts()).toContain("看看 a.ts 写了什么");

  await app.press("text:返回");
  expect(app.texts()).toContain("未命名会话");
  expect(app.texts()).not.toContain("看看 a.ts 写了什么");
});

test("消息与工具卡：折叠态只说「调了什么」，输出要点开才出现", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:正在跑的会话");

  // `app.texts()` 是文本节点的整段内容（代码块保留换行）—— 用 includes 判“某处出现了”
  const showsOutput = (): boolean => app.texts().some((text) => text.includes("第一行输出"));

  // 正文走 TextView（Markdown）：源码里的反引号不会被当成文本显示
  expect(app.texts()).toContain("它导出的是 useThing。");
  // 折叠态：工具名 + 入参摘要 + 规模，但**没有**输出正文
  expect(app.texts()).toContain("read_file");
  expect(app.texts()).toContain("src/a.ts");
  expect(app.texts()).toContain("3 行");
  expect(showsOutput()).toBe(false);

  await app.press("text:展开");
  expect(app.texts()).toContain("入参");
  expect(showsOutput()).toBe(true);

  await app.press("text:收起");
  expect(showsOutput()).toBe(false);
});

test("输入区：Enter 发出去、输入框清空、流尾只有一条（不重复）", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:正在跑的会话");

  await app.type("id:composer-input", "帮我看看 b.ts");
  await app.submit("id:composer-input");

  // 定稿消息由假电脑端的推送落进窗口；乐观行同时收口 —— 所以只该有**一条**
  await app.waitUntil(() => app.texts().includes("帮我看看 b.ts"));
  expect(app.count("text:帮我看看 b.ts")).toBe(1);
  // 发出去了才清草稿
  expect(app.value("id:composer-input")).toBe("");
});

test("中文输入法：组合中的拼音不算正文，结束后 Enter 才发", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:正在跑的会话");

  await app.type("id:composer-input", "abc");
  // 组合中（拼音还没选字）：它不该进草稿
  await app.compose("id:composer-input", "ni");
  expect(app.value("id:composer-input")).toBe("abc");
  expect(app.count("text:ni")).toBe(0);

  // 结束组合（不提交任何字）→ 草稿还是原来那句
  await app.compose("id:composer-input", "");
  expect(app.value("id:composer-input")).toBe("abc");

  // 真正的那一下 Enter 才发出去
  await app.submit("id:composer-input");
  await app.waitUntil(() => app.texts().includes("abc"));

  // ⚠️ 「组合期间按 Enter 不发送」这一条无头环境证不了：`submit()` 会先结束组合再交付回车，
  // 而真机上那一下是输入法选字。本端的闸在 `domain/composer.ts`（纯函数用例钉住），
  // 真机手验（Windows 微软拼音）是 docs/nsh-client/05 §8 的必验项。
});

test("离线：提示常驻，发送不动草稿", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:离线的会话");

  expect(app.texts()).toContain("未连接：这句没有发出去，草稿已保留");
  await app.type("id:composer-input", "在吗");
  await app.submit("id:composer-input");

  // 草稿是用户敲的，未连接时一个字都不能丢
  expect(app.value("id:composer-input")).toBe("在吗");
});

test("运行中：按钮变「停止」，点一下变「正在停止…」", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:正在跑的会话");

  expect(app.texts()).toContain("停止");
  await app.press("text:停止");
  await app.waitUntil(() => app.texts().includes("正在停止…"));
});

test("会话列表页只画全局卡片（会话未知的授权也得看得见）", async () => {
  const app = await open("./sessions-harness.tsx");
  const texts = app.texts();

  expect(texts).toContain("电脑上有个全局提问");
  expect(texts).toContain("会话未知");
  // 属于某个会话的卡片不在列表页（要进会话才看）
  expect(texts).not.toContain("先改哪一处？");
  expect(texts).not.toContain("高风险命令");
});

test("高风险授权：原文默认折叠；允许 → 二次确认 → 勾选后才能放行", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:正在跑的会话");

  expect(app.texts()).toContain("高风险");
  // 折叠态：看不到命令原文（避免「一眼扫过就点允许」）
  const showsCommand = (): boolean => app.texts().some((text) => text.includes("rm -rf build"));
  expect(showsCommand()).toBe(false);
  expect(app.texts()).toContain("原文已折叠，请展开核对后再决定");

  await app.press("id:h1-expand");
  expect(showsCommand()).toBe(true);

  // 允许 → 进入二次确认面板（此时还没有任何 RPC）
  await app.press("id:h1-allow");
  expect(app.texts()).toContain("高风险操作，请再次确认");
  expect(app.texts()).toContain("☐ 我已核对上述内容，确认放行");

  // 勾选后「确认放行」才成为可点的按钮
  await app.press("id:h1-ack");
  expect(app.texts()).toContain("☑ 我已核对上述内容，确认放行");
  await app.press("id:h1-confirm");

  // 电脑端接受 → 卡片消失（确认面板一起没）
  await app.waitUntil(() => !app.texts().includes("高风险操作，请再次确认"));
  expect(app.texts()).not.toContain("高风险命令");
});

test("终端内确认：只有「原样执行 / 拒绝」，没有暂存", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:正在跑的会话");

  expect(app.texts()).toContain("终端内确认");
  expect(app.texts()).toContain("原样执行");
  expect(app.texts()).toContain("需在电脑上编辑请用电脑");
  // 暂存只有高风险那张授权卡有 —— 终端内确认不能暂存
  expect(app.count("text:暂存")).toBe(1);
  expect(app.shows("id:t1-shelve")).toBe(false);
  expect(app.shows("id:h1-shelve")).toBe(true);
});

test("提问：选项可选中，提交后卡片消失", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:正在跑的会话");

  expect(app.texts()).toContain("先改哪一处？");
  // 未选时「提交」不是可点按钮（空回执发不出去）
  await app.press("id:c1-option-0");
  // 选中是**状态**（真圆点 + 主色描边），不再是正文前缀「✓ 」：屏幕阅读器与用例都读 checked
  // （`accessibility()` 把 checked 报成字符串 "true" / "false"）
  expect(app.accessibility("id:c1-option-0")?.checked).toBe("true");
  expect(app.accessibility("id:c1-option-1")?.checked).not.toBe("true");

  await app.press("id:c1-choose");
  await app.waitUntil(() => !app.texts().some((text) => text.includes("先改哪一处")));
});

// ── M7：自适应骨架与控件层 ──

test("桌面 1280：左栏列表常驻，右栏是选中的会话", async () => {
  const app = await open("./sessions-harness.tsx", { platform: "windows", width: 1280, height: 800 });

  // 没选会话：左栏列表在，右栏是空态
  expect(app.shows("id:shell-sidebar")).toBe(true);
  expect(app.shows("id:screen-no-session")).toBe(true);
  expect(app.texts()).toContain("没有选中的会话");

  await app.press("text:正在跑的会话");

  // 选中后：列表**仍然在屏上**（双栏的意义），右栏换成对话
  expect(app.shows("id:shell-sidebar")).toBe(true);
  expect(app.shows("id:screen-chat")).toBe(true);
  expect(app.shows("id:screen-no-session")).toBe(false);
  expect(app.texts()).toContain("看看 a.ts 写了什么");
  // 两栏的标题同时可见
  expect(app.texts()).toContain("会话");

  // 桌面上的「返回」= 清掉当前会话（右栏回空态），不是换页
  await app.press("text:返回");
  expect(app.shows("id:screen-no-session")).toBe(true);
  expect(app.shows("id:screen-chat")).toBe(false);
});

test("手机 390：单列翻页（进会话后列表不在屏上）", async () => {
  const app = await open("./sessions-harness.tsx");

  expect(app.shows("id:shell-sidebar")).toBe(false);
  expect(app.shows("id:screen-sessions")).toBe(true);

  await app.press("text:正在跑的会话");
  expect(app.shows("id:screen-sessions")).toBe(false);
  expect(app.shows("id:screen-chat")).toBe(true);

  await app.press("text:返回");
  expect(app.shows("id:screen-sessions")).toBe(true);
});

test("窗口拖窄到 700 以下：桌面双栏退回单列", async () => {
  const app = await open("./sessions-harness.tsx", { platform: "windows", width: 1280, height: 800 });
  await app.press("text:正在跑的会话");
  expect(app.shows("id:shell-sidebar")).toBe(true);

  // 660 < 700：侧栏 220 + 正文放不下一行 → 单列（列表要靠「返回」回去）
  await app.setViewport(660, 800);
  expect(app.shows("id:shell-sidebar")).toBe(false);
  expect(app.shows("id:screen-chat")).toBe(true);
});

test("选项行：选中与否是 ui/Card 的两个变体（底色真的变了）", async () => {
  const app = await open("./sessions-harness.tsx", { platform: "windows", width: 1280, height: 800 });
  await app.press("text:正在跑的会话");

  const before = app.viewStyle("id:c1-option-0")?.backgroundColor;
  await app.press("id:c1-option-0");
  const after = app.viewStyle("id:c1-option-0")?.backgroundColor;
  // 不写死颜色：断言「选中前后不是同一个底色」就够了
  expect(before === after).toBe(false);
});

test("ui/Button 保留了按钮语义（role=button）", async () => {
  const app = await open("./sessions-harness.tsx");
  await app.press("text:正在跑的会话");

  // 卡片上的「允许」是 ui/Button（nsh/base 的底座）：屏幕阅读器读得到它是按钮
  const node = app.accessibility("id:h1-allow");
  expect(node?.role).toBe("button");
});

import { effect, mount, platform, signal, untracked, View, windowSize } from "nsh";
import { Window } from "nsh/desktop";
import { ConnectionStore } from "./src/state/connection";
import { SessionsStore } from "./src/state/sessions";
import { ChatStore } from "./src/state/chat";
import { InteractionsStore } from "./src/state/interactions";
import { ConnectScreen } from "./src/screens/connect";
import { SessionsScreen } from "./src/screens/sessions";
import { ChatScreen } from "./src/screens/chat";
import { ProbeScreen } from "./src/screens/probe";
import { HostScreen } from "./src/screens/host";
import { HostStore } from "./src/state/host";
import { Shell } from "./src/screens/shell";
import { attachMainWindow, systemDesktopShell } from "./src/desktop/shell";
import { describeConnection } from "./src/domain/connection-copy";
import { copy } from "./src/domain/copy";
import { layoutFor, sidebarWidthFor } from "./src/domain/layout";
import { TitleBar, TITLE_BAR_HEIGHT } from "./src/ui";
import { installScrollbarTheme } from "./src/ui/scrollbar";
import { color } from "./src/ui/tokens";
import type { SessionSummaryDTO } from "./src/shared/remote/index";

// 本机模式是首页（与桌面端一致：一开就是对话），所以引擎跟着 app 一起起来，
// 不懒建 —— 懒建的话首屏会先闪一下空白再变成「正在打开本机引擎」。
//
// 数据根**暂时与桌面端分开**（各用各的库）：共库那条路已经建好（数据根切换 / 桌面端互斥探针 /
// 导入源 / 面板提示都有，见 08 §8.28），只差这一个开关。改成 `true` 就是零迁移共库，
// 代价是两个进程不能同时跑 —— 所以切换前先确认没人同时开两边。
//
// ⚠️ 不许按 `process.dataDir !== null` 之类的运行时条件自动开：App 一挂载就会 `open()`，
// 无头用例里那就是用户的真实库（踩过，见 08 §8.28）。
const SHARED_DATA_ROOT = false;
const host = new HostStore({ shared: SHARED_DATA_ROOT });
void host.open();

// 滚动条主题是**全局**的（底座套到所有 `Scroll` / `List`）：挂载前装一次即可，见 `ui/scrollbar.ts`
installScrollbarTheme();

// 托盘 / 关闭按钮 / 「再次启动」的宿主层（P2-10）：模块级，窗口重开也不重建
const shell = systemDesktopShell();

// 客端（连电脑）的三份状态仍放模块级：页面挂载/卸载不该丢链路、会话列表或已加载的消息窗口。
// `process.dataDir` 是设备记录与凭证的落点（nsh 没有 data_dir()，由 host 给，见 docs/nsh-client/01 §9.8）。
const sessions = new SessionsStore();
// 待应答交互是**全局**的（不属于某个会话，也不随会话窗口重建）
const interactions = new InteractionsStore();
const store = new ConnectionStore({
  dataDir: process.dataDir,
  // 只在**新链路就绪**时挂：重连拿到的是全新 Endpoint，旧端点上的订阅都已经没了。
  // `list.changed` 是全局事件，不需要 `host.session.subscribe`（见 state/sessions.ts 文件头）；
  // 消息的四个事件同理（见 state/chat.ts 文件头）。
  onEndpointReady: (endpoint) => {
    sessions.attach(endpoint);
    chat.attach(endpoint);
    interactions.attach(endpoint);
  },
});
const chat = new ChatStore({
  // 两阶段加载的门：必须看**电脑端** hello 应答里的能力，不是本端声明了什么
  can: (capability) => store.state().capabilities.indexOf(capability) >= 0,
});

function App() {
  const page = signal<"host" | "sessions" | "chat" | "diagnostics">("host");
  // 托盘只需起一次；effect 的返回值是卸载时的收尾（收掉图标与订阅）
  effect(() => shell.start());
  /**
   * 诊断页的返回落点：它有两个入口（本机模式的侧栏 / 登录页），
   * 固定回某一页会让另一处的用户多跳一次。
   */
  const probeBack = signal<"host" | "sessions">("host");
  /**
   * 「上线后自动进入该进的会话」只做一次。
   *
   * 用普通变量而不是 signal：它不参与渲染，只在状态迁移时翻转 —— 否则每点一次「返回」，
   * 绑定一重算就又被拽回会话页。
   */
  let autoEnterPending = true;

  effect(() => {
    const status = store.state().status;
    if (status !== "online") {
      autoEnterPending = true;
      // 回登录态（主动断开 / 重连用尽 / 硬拒绝）：会话与消息都属于上一台电脑。
      // `untracked` 让这次写入不成为本 effect 的依赖（否则 reset 写完会再触发自己一轮）。
      untracked(() => {
        sessions.reset();
        chat.reset();
        interactions.reset();
      });
      return;
    }
    // 诊断页是用户主动打开的：不抢页面，等他自己返回
    if (!autoEnterPending || page() === "diagnostics" || !sessions.loaded()) return;
    autoEnterPending = false;
    untracked(() => {
      if (sessions.enterDefault()) page.set("chat");
    });
  });

  // 当前会话确定后拉它的窗口（自动进入、列表点击、重连后重进都走这一条）
  effect(() => {
    const sessionId = sessions.currentId();
    if (store.state().status !== "online" || !sessionId) return;
    if (chat.sessionId() === sessionId) return;
    untracked(() => void chat.open(sessionId));
  });

  /** 当前会话（列表里可能已改名 / 已删除，故每次都按 id 现取）。 */
  const currentSession = (): SessionSummaryDTO | undefined => {
    const id = sessions.currentId();
    return id ? sessions.sessions().find((item) => item.id === id) : undefined;
  };

  const online = (): boolean => store.state().status === "online" && store.state().link === "open";
  /**
   * 双栏判据：桌面 + 窗口够宽。
   *
   * NSH 没有 Tailwind 的响应式前缀（`md:` 一类不会生效），所以断点只能读 `windowSize()`。
   * 判据本身是纯函数（`domain/layout.ts`），用例能直接钉住。
   */
  const split = (): boolean => layoutFor(platform.desktop, windowSize().width) === "two-column";

  const openSession = (session: SessionSummaryDTO): void => {
    sessions.open(session.id);
    page.set("chat");
  };

  const sessionList = () => (
    <SessionsScreen
      store={sessions}
      interactions={interactions}
      subtitle={describeConnection(store.state())}
      selectedId={split() ? () => sessions.currentId() : undefined}
      onOpen={openSession}
      onDisconnect={() => {
        store.disconnect();
        page.set("sessions");
      }}
    />
  );

  const chatPage = () =>
    currentSession() ? (
      <ChatScreen
        store={chat}
        interactions={interactions}
        session={currentSession()!}
        online={online}
        onBack={() => {
          sessions.close();
          page.set("sessions");
        }}
      />
    ) : null;

  const openDiagnostics = (from: "host" | "sessions"): void => {
    probeBack.set(from);
    page.set("diagnostics");
  };

  return (
    // 窗口底 `window-bg`：只在那圈内容区外框的外侧露出来（与桌面端 `.WindowLayout` 同构）
    <View class="flex-1" style={{ backgroundColor: color("window-bg") }}>
      {/*
       * 窗口条在**根上**（B3 起）：桌面端任何一页都有顶条，而它同时是整窗唯一的拖动区
       * —— 留在 `host/index.tsx` 里的话，connect / sessions / probe 三页整窗不能拖。
       */}
      <TitleBar title={copy.appName} />
      {/*
       * 内容区：三边 1px 浅描边（桌面端 `.window-content`：`border: 1px solid border-color-light`
       * + `border-top: none`）。顶边不画 —— 它贴着标题栏，画了就是两条线。
       */}
      <View
        class="flex-1"
        style={{
          borderWidth: 1,
          borderTopWidth: 0,
          borderColor: color("border-light"),
          overflow: "hidden",
        }}
      >
        {page() === "host" ? (
          <HostScreen
            store={host}
            onOpenConnect={() => page.set("sessions")}
            onOpenDiagnostics={() => openDiagnostics("host")}
          />
        ) : page() === "diagnostics" ? (
          <ProbeScreen onBack={() => page.set(probeBack())} />
        ) : store.state().status !== "online" ? (
          <ConnectScreen
            store={store}
            onOpenDiagnostics={() => openDiagnostics("sessions")}
            onOpenHost={() => page.set("host")}
          />
        ) : (
          <Shell
            split={split}
            sidebarWidth={() => sidebarWidthFor(windowSize().width)}
            onChatPage={() => page() === "chat"}
            list={sessionList}
            chat={chatPage}
          />
        )}
      </View>
    </View>
  );
}

// 自绘标题栏（与桌面端一致）：系统标题栏不再画，右上角三颗按钮由 `ui/title-bar` 提供。
//
// `closeOnPress: false`：关闭按钮先问应用（P2-10）。托盘在时藏到托盘、进程与运行继续；
// 托盘没起来时 `closeRequested` 直接退出 —— 绝不让窗口隐身后无处可召回。
mount(() => (
  <Window
    id="main"
    titleBar={{ style: "hidden", height: TITLE_BAR_HEIGHT }}
    closeOnPress={false}
    onClosePress={() => shell.closeRequested()}
    ref={(node) => attachMainWindow(node)}
  >
    {App}
  </Window>
));

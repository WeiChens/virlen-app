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
import { describeConnection } from "./src/domain/connection-copy";
import { copy } from "./src/domain/copy";
import { EmptyState, Screen } from "./src/ui";
import type { SessionSummaryDTO } from "./src/shared/remote/index";

// 三份状态都放在模块级：页面挂载/卸载不该丢链路、会话列表或已加载的消息窗口。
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

/**
 * 桌面双栏的断点。
 *
 * NSH 没有 Tailwind 的响应式前缀（实测 `md:` 一类不会生效），窗口尺寸只能读
 * `windowSize()`。计划里写的「只用 platform.desktop 与断点」在这里落到一件事上：
 * **桌面且够宽**才双栏；窗口被拖到 700 以下就退回手机那套翻页（否则右栏放不下一行正文）。
 */
const SPLIT_MIN_WIDTH = 700;
/** 侧栏宽度：窗口 ≥1000 用 280，更窄时收一档（给正文留位置）。 */
const SIDEBAR_WIDE = 280;
const SIDEBAR_NARROW = 220;
const SIDEBAR_WIDE_FROM = 1000;

function App() {
  const page = signal<"sessions" | "chat" | "diagnostics">("sessions");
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

  /** 双栏：桌面并且窗口够宽（见 `SPLIT_MIN_WIDTH`）。 */
  const twoColumn = (): boolean => platform.desktop && windowSize().width >= SPLIT_MIN_WIDTH;
  const sidebarWidth = (): number =>
    windowSize().width >= SIDEBAR_WIDE_FROM ? SIDEBAR_WIDE : SIDEBAR_NARROW;

  const openSession = (session: SessionSummaryDTO): void => {
    sessions.open(session.id);
    page.set("chat");
  };

  const sessionList = () => (
    <SessionsScreen
      store={sessions}
      interactions={interactions}
      subtitle={describeConnection(store.state())}
      selectedId={twoColumn() ? () => sessions.currentId() : undefined}
      onOpen={openSession}
      onDisconnect={() => {
        store.disconnect();
        page.set("sessions");
      }}
    />
  );

  return (
    <View class="flex-1 bg-background">
      {page() === "diagnostics" ? (
        <ProbeScreen onBack={() => page.set("sessions")} />
      ) : store.state().status !== "online" ? (
        <ConnectScreen store={store} onOpenDiagnostics={() => page.set("diagnostics")} />
      ) : twoColumn() ? (
        // 桌面：左列表（常驻）+ 右对话。此时「返回」= 清掉当前会话，右栏回到空态。
        <View style={{ flex: 1, flexDirection: "row" }}>
          <View
            style={{
              width: sidebarWidth(),
              backgroundColor: "var(--card)",
              borderRightWidth: 1,
              borderColor: "var(--border)",
            }}
          >
            {sessionList()}
          </View>
          <View style={{ flex: 1 }}>
            {currentSession() ? (
              <ChatScreen
                store={chat}
                interactions={interactions}
                session={currentSession()!}
                online={() => store.state().status === "online" && store.state().link === "open"}
                onBack={() => sessions.close()}
              />
            ) : (
              <Screen testID="screen-no-session">
                <EmptyState title={copy.noSessionSelected} hint={copy.noSessionSelectedHint} />
              </Screen>
            )}
          </View>
        </View>
      ) : page() === "chat" && currentSession() ? (
        <ChatScreen
          store={chat}
          interactions={interactions}
          session={currentSession()!}
          online={() => store.state().status === "online" && store.state().link === "open"}
          onBack={() => {
            sessions.close();
            page.set("sessions");
          }}
        />
      ) : (
        sessionList()
      )}
    </View>
  );
}

mount(() => <Window id="main">{App}</Window>);

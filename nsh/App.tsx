import { effect, mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { HostScreen } from "./src/screens/host";
import { HostStore } from "./src/state/host";
import { attachMainWindow, systemDesktopShell } from "./src/desktop/shell";
import { copy } from "./src/domain/copy";
import { TitleBar, TITLE_BAR_HEIGHT } from "./src/ui";
import { installScrollbarTheme } from "./src/ui/scrollbar";
import { color } from "./src/ui/tokens";

// 一开就是对话（与桌面端一致）：引擎跟着 app 一起起来，不懒建 ——
// 懒建的话首屏会先闪一下空白再变成「正在打开本机引擎」。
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

function App() {
  // 托盘只需起一次；effect 的返回值是卸载时的收尾（收掉图标与订阅）
  effect(() => shell.start());

  return (
    // 窗口底 `window-bg`：只在那圈内容区外框的外侧露出来（与桌面端 `.WindowLayout` 同构）
    <View class="flex-1" style={{ backgroundColor: color("window-bg") }}>
      {/*
       * 窗口条在**根上**：它同时是整窗唯一的拖动区 —— 留在 `host/index.tsx` 里的话，
       * 以后再加页面就整窗不能拖。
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
        <HostScreen store={host} />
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

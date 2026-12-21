import { TanStackDevtools } from "@chord/com.npmjs.tanstack__react-devtools";
import { useMutation } from "@chord/com.npmjs.tanstack__react-query";
import { Link, Outlet, useRouterState } from "@chord/com.npmjs.tanstack__react-router";
import { TanStackRouterDevtoolsPanel } from "@chord/com.npmjs.tanstack__react-router-devtools";
import { taurpc } from "@chord/dev.improve.chord.api.taurpc";
import { Button } from "@chord/dev.improve.chord.components.ui.button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@chord/dev.improve.chord.components.ui.collapsible";
import {
  ResizableHandle,
  ResizablePanel,
  ResizablePanelGroup,
  usePanelRef,
} from "@chord/dev.improve.chord.components.ui.resizable";
import { toast } from "@chord/dev.improve.chord.components.ui.toast";
import {
  desktopPlatform,
  useAppUpdateState,
  useSettingsState,
} from "@chord/dev.improve.chord.lib.state";
import {
  SettingsInspectorProvider,
  useSettingsInspectorHost,
} from "@chord/dev.improve.chord.routes.settings._components.inspector";
import { LogStreamProvider } from "@chord/dev.improve.chord.routes.settings._components.log-stream";
import { PermissionsDialog } from "@chord/dev.improve.chord.routes.settings._components.permissions-dialog";
import { UpdateCard } from "@chord/dev.improve.chord.routes.settings._components.update-card";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Command,
  ChevronRight,
  ExternalLink,
  FlaskConical,
  Keyboard,
  Braces,
  PanelLeft,
  Settings2,
  SquareTerminal,
  Terminal,
  TriangleAlert,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";

/**
 * Each page's description shows under its title in the window header, so every page says what
 * it's for. Advanced pages run from everyday tools to the reset that can't be undone.
 */
const navigationGroups = [
  {
    label: "Configuration",
    collapsible: false,
    items: [
      {
        label: "General",
        to: "/settings/general",
        icon: Settings2,
        description: "Startup, permissions and how chord mode looks.",
      },
      {
        label: "Chords",
        to: "/settings/chords",
        icon: Keyboard,
        description: "Your packages, your own chords and third-party code.",
      },
    ],
  },
  {
    label: "Advanced",
    collapsible: true,
    items: [
      {
        label: "Macros",
        to: "/settings/macros",
        icon: Braces,
        description: "Saved text and key presses you can insert while typing a chord.",
      },
      {
        label: "Global Shortcuts",
        to: "/settings/global-shortcuts",
        icon: Command,
        description: "Shortcuts packages reserve so Chord can trigger actions inside apps.",
      },
      {
        label: "Command Line",
        to: "/settings/command-line",
        icon: SquareTerminal,
        description: "Run chords and scripts from Terminal with the chord command.",
      },
      {
        label: "Log",
        to: "/settings/log",
        icon: Terminal,
        description: "What Chord has been doing, for tracking down problems.",
      },
      {
        label: "Experiments",
        to: "/settings/experiments",
        icon: FlaskConical,
        description: "Try features and releases before they're ready for everyone.",
      },
      {
        label: "Danger Zone",
        to: "/settings/danger",
        icon: TriangleAlert,
        description: "Actions that can't be undone.",
      },
    ],
  },
] as const;

function handleTitleBarMouseDown(event: React.MouseEvent<HTMLElement>) {
  if (event.buttons !== 1) {
    return;
  }

  const window = getCurrentWindow();
  void (event.detail === 2 ? window.toggleMaximize() : window.startDragging());
}

/** The sidebar's width until the person drags its edge: 15.5rem. */
const SIDEBAR_WIDTH = 248;
const SIDEBAR_MIN_WIDTH = 200;
const SIDEBAR_MAX_WIDTH = 360;
const INSPECTOR_WIDTH = 440;
const INSPECTOR_MIN_WIDTH = 320;
const MAIN_MIN_WIDTH = 340;
const SIDEBAR_WIDTH_KEY = "chord.settings.sidebarWidth";
const INSPECTOR_WIDTH_KEY = "chord.settings.inspectorWidth";

/** A width the person dragged a panel to, kept between windows. */
function storedWidth(key: string, fallback: number, min: number) {
  const width = Number(localStorage.getItem(key));
  return Number.isFinite(width) && width >= min ? width : fallback;
}

function SettingsShell({ children }: { children: React.ReactNode }) {
  const settings = useSettingsState();
  // Waiting for the saved state keeps a collapsed sidebar from opening and sliding shut.
  if (settings.isPending) {
    return (
      <div role="status" aria-label="Loading settings" className="h-full w-full bg-background" />
    );
  }
  return (
    <SettingsLayout savedSidebarCollapsed={settings.data?.isSettingsSidebarCollapsed ?? false}>
      {children}
    </SettingsLayout>
  );
}

function SettingsLayout({
  savedSidebarCollapsed,
  children,
}: {
  savedSidebarCollapsed: boolean;
  children: React.ReactNode;
}) {
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  });
  const isAdvancedPage = navigationGroups.some(
    (group) =>
      group.collapsible &&
      group.items.some((item) => pathname === item.to || pathname === `${item.to}/`),
  );
  const [advancedOpen, setAdvancedOpen] = useState(isAdvancedPage);
  const appUpdate = useAppUpdateState();
  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const sidebarRef = usePanelRef();
  // What the person chose, which is saved, and what the window shows: the sidebar makes way
  // for the panel in a narrow window, and comes back when it closes.
  const [sidebarChoice, setSidebarChoice] = useState(savedSidebarCollapsed);
  const [isSidebarCollapsed, setSidebarCollapsed] = useState(savedSidebarCollapsed);
  const [sidebarWidth, setSidebarWidth] = useState(() =>
    storedWidth(SIDEBAR_WIDTH_KEY, SIDEBAR_WIDTH, SIDEBAR_MIN_WIDTH),
  );
  // Panels take their default size once: a new one makes the layout treat the end of a drag
  // as not the person's doing.
  const [sidebarDefaultSize] = useState(savedSidebarCollapsed ? 0 : sidebarWidth);
  // Widths seen during a drag, kept once it ends open: a drag that collapses a panel passes
  // through its smallest width, which shouldn't become the width it reopens at. Each press
  // in the window starts them afresh, and only the panel whose edge was pressed keeps its
  // width: dragging one edge can push the other panel aside.
  const draggedWidths = useRef<{
    edge?: "sidebar" | "inspector";
    sidebar?: number;
    inspector?: number;
  }>({});
  const saveSidebarCollapsed = useMutation({
    mutationFn: (collapsed: boolean) => taurpc.setSettingsSidebarCollapsed(collapsed),
    meta: { inlineError: true },
    onError: () => toast.danger("Could not save whether the sidebar is shown."),
  });
  const {
    open: inspectorOpen,
    setTarget: setInspectorTarget,
    requestClose: closeInspector,
    host: inspectorHost,
  } = useSettingsInspectorHost();
  // The panel stays in the layout, collapsed while no page shows anything in it.
  const inspectorRef = usePanelRef();
  // The log fills the window and scrolls inside itself.
  const fillsWindow = pathname === "/settings/log" || pathname === "/settings/log/";
  const currentPage = navigationGroups
    .map((group) => group.items.find((item) => pathname === item.to || pathname === `${item.to}/`))
    .find((item) => item !== undefined);

  // Opens and closes the panel as pages show and hide it. Opening, it takes the width it was
  // last dragged to, short of squeezing the page; in a narrow window the sidebar narrows or
  // collapses to make room. Closing, the sidebar goes back to how the person left it.
  useEffect(() => {
    const inspector = inspectorRef.current;
    const sidebar = sidebarRef.current;
    if (!inspector || !sidebar) return;
    if (inspectorOpen) {
      if (!inspector.isCollapsed()) return;
      const room = window.innerWidth - MAIN_MIN_WIDTH - INSPECTOR_MIN_WIDTH;
      let sidebarSize = sidebar.isCollapsed() ? 0 : sidebar.getSize().inPixels;
      if (sidebarSize > room) {
        sidebarSize = room >= SIDEBAR_MIN_WIDTH ? room : 0;
        if (sidebarSize > 0) {
          sidebar.resize(sidebarSize);
        } else {
          sidebar.collapse();
        }
      }
      const width = Math.min(
        storedWidth(INSPECTOR_WIDTH_KEY, INSPECTOR_WIDTH, INSPECTOR_MIN_WIDTH),
        window.innerWidth - sidebarSize - MAIN_MIN_WIDTH,
      );
      inspector.resize(Math.max(INSPECTOR_MIN_WIDTH, width));
      return;
    }
    if (!inspector.isCollapsed()) inspector.collapse();
    if (sidebarChoice) {
      if (!sidebar.isCollapsed()) sidebar.collapse();
    } else if (Math.abs(sidebar.getSize().inPixels - sidebarWidth) >= 1) {
      sidebar.resize(sidebarWidth);
    }
  }, [inspectorOpen, inspectorRef, sidebarChoice, sidebarRef, sidebarWidth]);

  useEffect(() => {
    scrollContainerRef.current?.scrollTo({ top: 0 });
    if (isAdvancedPage) {
      setAdvancedOpen(true);
    }
  }, [pathname, isAdvancedPage]);

  const sidebarToggleLabel = isSidebarCollapsed ? "Show Sidebar" : "Hide Sidebar";
  const hasUpdateCard = appUpdate.data !== undefined && appUpdate.data.status !== "idle";

  /** The person collapsed or expanded the sidebar, with its button or by dragging its edge. */
  function chooseSidebar(collapsed: boolean) {
    if (collapsed === sidebarChoice) return;
    setSidebarChoice(collapsed);
    saveSidebarCollapsed.mutate(collapsed);
  }

  return (
    <SettingsInspectorProvider host={inspectorHost}>
      <div className="settings-window-shell relative flex min-h-0 h-full w-full">
        {/* Beside the traffic lights, where it stays put whether the sidebar is open or not.
            Their centres sit 26px from the top (`traffic_light_position` in settings_ui.rs),
            so this 28px button starts 14px above that. */}
        <button
          type="button"
          aria-controls="settings-sidebar"
          aria-expanded={!isSidebarCollapsed}
          aria-label={sidebarToggleLabel}
          title={sidebarToggleLabel}
          className="absolute left-[84px] top-[12px] z-10 flex size-7 items-center justify-center rounded-lg text-sidebar-foreground/60 outline-none hover:bg-foreground/5 hover:text-sidebar-foreground focus-visible:ring-2 focus-visible:ring-ring"
          onClick={() => {
            const sidebar = sidebarRef.current;
            if (!sidebar) return;
            if (isSidebarCollapsed) {
              sidebar.resize(sidebarWidth);
            } else {
              sidebar.collapse();
            }
            // With the panel open in a narrow window there may be no room to show it.
            if (sidebar.isCollapsed() !== isSidebarCollapsed) {
              chooseSidebar(!isSidebarCollapsed);
            }
          }}
        >
          <PanelLeft className="size-4" strokeWidth={1.8} />
        </button>

        <ResizablePanelGroup
          id="settings-window"
          className="min-h-0"
          // A drag starts with a press; sizes from before it, such as the sidebar making way
          // for the panel, aren't the person's.
          onPointerDownCapture={(event) => {
            const sidebarEdge = sidebarRef.current?.getSize().inPixels ?? 0;
            const inspectorEdge =
              window.innerWidth - (inspectorRef.current?.getSize().inPixels ?? 0);
            draggedWidths.current = {
              edge:
                Math.abs(event.clientX - sidebarEdge) <= Math.abs(event.clientX - inspectorEdge)
                  ? "sidebar"
                  : "inspector",
            };
          }}
          onLayoutChanged={(_layout, { isUserInteraction }) => {
            // Re-rendering reports the layout too, as not the person's doing; only the end of
            // a drag keeps its widths.
            if (!isUserInteraction) return;
            const { edge, sidebar, inspector } = draggedWidths.current;
            draggedWidths.current = {};
            if (edge === "sidebar" && sidebar !== undefined) {
              chooseSidebar(sidebar < 1);
            }
            if (edge === "sidebar" && sidebar !== undefined && sidebar >= SIDEBAR_MIN_WIDTH) {
              setSidebarWidth(sidebar);
              localStorage.setItem(SIDEBAR_WIDTH_KEY, String(Math.round(sidebar)));
            }
            if (
              edge === "inspector" &&
              inspector !== undefined &&
              inspector >= INSPECTOR_MIN_WIDTH
            ) {
              localStorage.setItem(INSPECTOR_WIDTH_KEY, String(Math.round(inspector)));
            }
          }}
        >
          <ResizablePanel
            id="settings-sidebar"
            panelRef={sidebarRef}
            collapsible
            collapsedSize={0}
            defaultSize={sidebarDefaultSize}
            minSize={SIDEBAR_MIN_WIDTH}
            maxSize={SIDEBAR_MAX_WIDTH}
            groupResizeBehavior="preserve-pixel-size"
            onResize={({ inPixels }) => {
              setSidebarCollapsed(inPixels < 1);
              draggedWidths.current.sidebar = inPixels;
            }}
            className="settings-window-sidebar h-full"
          >
            <aside
              aria-label="Settings sidebar"
              inert={isSidebarCollapsed}
              className="flex h-full select-none flex-col overflow-hidden text-sidebar-foreground"
            >
              <div className="h-[50px] shrink-0" onMouseDown={handleTitleBarMouseDown} />

              {/* A minimum width, so the links are clipped as the sidebar closes instead of
                  reflowing. */}
              <nav
                aria-label="Settings"
                className={`min-h-0 w-full min-w-[200px] flex-1 overflow-y-auto px-2.5 pt-1 ${hasUpdateCard ? "pb-24" : "pb-4"}`}
              >
                {navigationGroups.map((group) => (
                  <Collapsible
                    key={group.label}
                    className="py-2"
                    open={group.collapsible ? advancedOpen : true}
                    onOpenChange={group.collapsible ? setAdvancedOpen : undefined}
                  >
                    {group.collapsible ? (
                      <CollapsibleTrigger className="group/advanced flex h-6 w-full items-center px-2.5 py-0 text-[11px] font-semibold tracking-[0.01em] text-sidebar-foreground/70 hover:text-sidebar-foreground/70">
                        {group.label}
                        <ChevronRight className="ml-auto size-3 transition-transform group-aria-expanded/advanced:rotate-90" />
                      </CollapsibleTrigger>
                    ) : (
                      <div className="flex h-6 items-center px-2.5 text-[11px] font-semibold tracking-[0.01em] text-sidebar-foreground/70">
                        {group.label}
                      </div>
                    )}
                    <CollapsibleContent>
                      <ul className="flex flex-col gap-0.5">
                        {group.items.map((item) => {
                          const isActive = pathname === item.to || pathname === `${item.to}/`;
                          const Icon = item.icon;

                          return (
                            <li key={item.to}>
                              <Link
                                to={item.to}
                                aria-current={isActive ? "page" : undefined}
                                data-active={isActive || undefined}
                                className="flex h-8 items-center gap-2 rounded-[8px] px-2.5 text-[13px] font-medium text-sidebar-foreground/85 outline-none hover:bg-foreground/5 focus-visible:ring-2 focus-visible:ring-ring data-active:bg-primary data-active:text-primary-foreground data-active:shadow-[inset_0_0_0_0.5px_rgba(0,0,0,0.08)] data-active:hover:bg-primary data-active:hover:text-primary-foreground"
                              >
                                <Icon className="size-4 shrink-0" strokeWidth={1.8} />
                                <span>{item.label}</span>
                              </Link>
                            </li>
                          );
                        })}
                      </ul>
                    </CollapsibleContent>
                  </Collapsible>
                ))}
              </nav>
            </aside>
          </ResizablePanel>

          {/* Collapsed, the edge stays at the window's side, where dragging it reopens the
              sidebar; only its hairline goes. */}
          <ResizableHandle
            id="settings-sidebar-edge"
            aria-label="Resize Sidebar"
            className={
              isSidebarCollapsed ? "bg-transparent" : "bg-black/[0.08] dark:bg-white/[0.08]"
            }
          />

          <ResizablePanel id="settings-main" minSize={MAIN_MIN_WIDTH} className="h-full">
            <main className="settings-content-surface flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-background">
              <header
                data-sidebar-collapsed={isSidebarCollapsed || undefined}
                className="flex h-[62px] shrink-0 items-center justify-between gap-3 px-4 data-sidebar-collapsed:pl-[120px]"
                onMouseDown={handleTitleBarMouseDown}
              >
                <div className="min-w-0 cursor-default select-none">
                  <h1 className="settings-page-title">{currentPage?.label ?? "Chord"}</h1>
                  {currentPage?.description && (
                    <p className="settings-page-description truncate">{currentPage.description}</p>
                  )}
                </div>
                {currentPage?.to === "/settings/chords" && (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="shrink-0"
                    onMouseDown={(event) => event.stopPropagation()}
                    onClick={() => {
                      void openUrl("https://trychord.app/packages").catch(() =>
                        toast.danger("Could not open the Chord catalog."),
                      );
                    }}
                  >
                    Browse Chords
                    <ExternalLink aria-hidden="true" />
                  </Button>
                )}
              </header>
              <div
                ref={scrollContainerRef}
                className={
                  fillsWindow
                    ? "settings-page-scroll min-h-0 flex-1 overflow-hidden bg-background"
                    : "settings-page-scroll min-h-0 flex-1 overflow-y-auto bg-background"
                }
              >
                <div
                  className={
                    fillsWindow
                      ? `settings-page-content h-full w-full px-6 pt-4 ${isSidebarCollapsed && hasUpdateCard ? "pb-28" : "pb-6"}`
                      : `settings-page-content mx-auto w-full max-w-[960px] px-6 pt-4 ${isSidebarCollapsed && hasUpdateCard ? "pb-28" : "pb-10"}`
                  }
                >
                  {children}
                </div>
              </div>
            </main>
          </ResizablePanel>

          {/* A page's editor or details, beside it, while the page shows one. */}
          <ResizableHandle
            id="settings-inspector-edge"
            aria-label="Resize Editor"
            disabled={!inspectorOpen}
            className={
              inspectorOpen
                ? "bg-black/[0.08] dark:bg-white/[0.08]"
                : "pointer-events-none bg-transparent"
            }
          />
          <ResizablePanel
            id="settings-inspector"
            panelRef={inspectorRef}
            collapsible
            collapsedSize={0}
            defaultSize={0}
            minSize={INSPECTOR_MIN_WIDTH}
            groupResizeBehavior="preserve-pixel-size"
            onResize={({ inPixels }, _id, previous) => {
              draggedWidths.current.inspector = inPixels;
              // Dragged shut: the page closes what it was showing.
              if (inPixels < 1 && previous && previous.inPixels >= 1) {
                closeInspector();
              }
            }}
            className="h-full"
          >
            <div
              ref={setInspectorTarget}
              inert={!inspectorOpen}
              className="h-full min-w-0 bg-background"
            />
          </ResizablePanel>
        </ResizablePanelGroup>

        {/* Over the sidebar's corner, so collapsing the sidebar doesn't hide it. */}
        <div
          className="absolute bottom-3 left-3 z-10"
          style={{ width: (isSidebarCollapsed ? SIDEBAR_WIDTH : sidebarWidth) - 25 }}
        >
          <UpdateCard />
        </div>
      </div>
    </SettingsInspectorProvider>
  );
}

export function SettingsPage() {
  const [permissionDialogDismissed, setPermissionDialogDismissed] = useState(false);

  return (
    <LogStreamProvider>
      <SettingsShell>
        <Outlet />
      </SettingsShell>
      {desktopPlatform === "macos" && !permissionDialogDismissed ? (
        <PermissionsDialog
          onDismiss={() => {
            setPermissionDialogDismissed(true);
          }}
        />
      ) : null}
      {import.meta.env.DEV ? (
        <TanStackDevtools
          config={{
            position: "bottom-right",
          }}
          plugins={[
            {
              name: "TanStack Router",
              render: <TanStackRouterDevtoolsPanel />,
            },
          ]}
        />
      ) : null}
    </LogStreamProvider>
  );
}

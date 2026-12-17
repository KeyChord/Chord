import {
  createContext,
  type MouseEvent,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { PanelRightClose } from "lucide-react";
import { createPortal } from "react-dom";

/**
 * The Settings window's right-hand panel. The window owns the panel and its place in the
 * layout; a page fills it by rendering `SettingsInspector`, whose contents are portalled in,
 * so they keep the page's state and context.
 */
type InspectorHost = {
  /** The element the contents go into; null until the panel has mounted. */
  target: HTMLElement | null;
  /** Shows the panel until the returned function is called. */
  show: () => () => void;
  /** Hides the panel: asks the page showing it to close. */
  requestClose: () => void;
  /** The page's close handler, called when the panel is collapsed by dragging. */
  setOnClose: (onClose: (() => void) | null) => void;
};

const InspectorContext = createContext<InspectorHost | null>(null);

/** Held by the window: whether a page is showing the panel, and where its contents go. */
export function useSettingsInspectorHost() {
  const [shown, setShown] = useState(0);
  const [target, setTarget] = useState<HTMLElement | null>(null);
  const onClose = useRef<(() => void) | null>(null);
  const show = useCallback(() => {
    setShown((count) => count + 1);
    return () => setShown((count) => count - 1);
  }, []);
  const setOnClose = useCallback((handler: (() => void) | null) => {
    onClose.current = handler;
  }, []);
  const requestClose = useCallback(() => onClose.current?.(), []);
  const host = useMemo<InspectorHost>(
    () => ({ target, show, requestClose, setOnClose }),
    [target, show, requestClose, setOnClose],
  );
  return { open: shown > 0, setTarget, requestClose, host };
}

export function SettingsInspectorProvider({
  host,
  children,
}: {
  host: InspectorHost;
  children: ReactNode;
}) {
  return <InspectorContext.Provider value={host}>{children}</InspectorContext.Provider>;
}

/**
 * Shows `children` in the window's right-hand panel while mounted. `onClose` runs when the
 * person collapses the panel by dragging its edge. Outside a Settings window (tests,
 * stories) the contents render in place.
 */
export function SettingsInspector({
  onClose,
  children,
}: {
  onClose: () => void;
  children: ReactNode;
}) {
  const host = useContext(InspectorContext);
  const show = host?.show;
  const setOnClose = host?.setOnClose;
  // Layout effects, so the panel opens in the same frame as the page asks for it.
  useLayoutEffect(() => show?.(), [show]);
  useLayoutEffect(() => {
    setOnClose?.(onClose);
    return () => setOnClose?.(null);
  }, [setOnClose, onClose]);
  if (!host) return <>{children}</>;
  return host.target ? createPortal(children, host.target) : null;
}

function handleTitleBarMouseDown(event: MouseEvent<HTMLElement>) {
  // Only the bar itself moves the window, not its buttons.
  if (event.buttons !== 1 || event.target !== event.currentTarget) return;
  const window = getCurrentWindow();
  void (event.detail === 2 ? window.toggleMaximize() : window.startDragging());
}

/**
 * The panel's title bar: what it shows, and a button that hides it. It sits level with the
 * page's own title and, like it, moves the window when dragged.
 */
export function SettingsInspectorHeader({
  icon,
  title,
  subtitle,
  closeLabel,
  onClose,
}: {
  icon?: ReactNode;
  title: ReactNode;
  subtitle?: ReactNode;
  closeLabel: string;
  onClose: () => void;
}) {
  return (
    <header
      className="flex h-[62px] shrink-0 items-center gap-2.5 pl-4 pr-3"
      onMouseDown={handleTitleBarMouseDown}
    >
      {icon && (
        <span className="mac-icon pointer-events-none" aria-hidden="true">
          {icon}
        </span>
      )}
      <div className="pointer-events-none min-w-0 flex-1 cursor-default select-none">
        <h2 className="truncate text-[13px] font-semibold leading-[17px]">{title}</h2>
        {subtitle && (
          <p className="truncate text-[11px] leading-[14px] text-muted-foreground">{subtitle}</p>
        )}
      </div>
      <button
        type="button"
        aria-label={closeLabel}
        title={closeLabel}
        className="flex size-7 shrink-0 items-center justify-center rounded-lg text-foreground/60 outline-none hover:bg-foreground/5 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
        onClick={onClose}
      >
        <PanelRightClose className="size-4" strokeWidth={1.8} />
      </button>
    </header>
  );
}

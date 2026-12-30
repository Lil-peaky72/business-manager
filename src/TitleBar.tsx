import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Square, X } from "lucide-react";
import { LogoMark } from "./Logo";
import { t } from "./i18n";

/** The window's own frame. Dragging and double-clicking the bar work as on any window. */
export function TitleBar() {
  const act = (action: "minimize" | "toggleMaximize" | "close") => () => { void getCurrentWindow()[action]().catch((error: unknown) => console.error("window control failed", error)); };
  return <div className="title-bar" data-tauri-drag-region>
    <LogoMark size={18} />
    <div className="window-buttons">
      <button type="button" aria-label={t("Minimise")} onClick={act("minimize")}><Minus size={16} /></button>
      <button type="button" aria-label={t("Maximise or restore")} onClick={act("toggleMaximize")}><Square size={13} /></button>
      <button type="button" aria-label={t("Close window")} className="close" onClick={act("close")}><X size={17} /></button>
    </div>
  </div>;
}

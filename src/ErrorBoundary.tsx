import { Component, type ErrorInfo, type ReactNode } from "react";
import { t } from "./i18n";

export class ErrorBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  override state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  override componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("screen failed to render", error, info.componentStack);
  }

  override render() {
    if (!this.state.failed) return this.props.children;
    return (
      <main className="notice">
        <div role="alert">
          <h1>{t("This screen stopped working")}</h1>
          <p>{t("Reload the application. If it happens again, contact support.")}</p>
        </div>
        <button type="button" onClick={() => window.location.reload()}>{t("Reload")}</button>
      </main>
    );
  }
}

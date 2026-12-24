import { Component, type ErrorInfo, type ReactNode } from "react";
import { logDiagnostic } from "../utils/diagnostics";

interface Props {
  children: ReactNode;
}

interface State {
  hasError: boolean;
  message: string;
  stack: string;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { hasError: false, message: "", stack: "" };

  static getDerivedStateFromError(error: Error): State {
    return {
      hasError: true,
      message: error?.message || String(error),
      stack: error?.stack || "",
    };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("BytwCode UI crashed:", error, info);
    logDiagnostic(
      "error",
      "ErrorBoundary",
      error?.message || String(error),
      [error?.stack, info?.componentStack].filter(Boolean).join("\n"),
    );
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="flex h-full flex-col items-center justify-center gap-3 bg-background p-6">
          <div className="w-[460px] max-w-[95vw] rounded-xl border border-destructive/40 bg-card p-5 shadow-xl">
            <h2>Something went wrong</h2>
            <p className="break-words text-[13.5px] text-foreground">{this.state.message}</p>
            {this.state.stack && <pre className="max-h-48 overflow-y-auto whitespace-pre-wrap break-all rounded-lg bg-muted p-2.5 font-mono text-[11.5px] text-muted-foreground">{this.state.stack}</pre>}
            <button
              type="button"
              className="mt-1 rounded-lg bg-primary px-4 py-2 text-[13px] font-medium text-primary-foreground hover:opacity-85"
              onClick={() => {
                this.setState({ hasError: false, message: "", stack: "" });
                window.location.reload();
              }}
            >
              Reload app
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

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
        <div className="error-fallback">
          <div className="error-fallback-card">
            <h2>Something went wrong</h2>
            <p className="error-fallback-msg">{this.state.message}</p>
            {this.state.stack && <pre className="error-fallback-stack">{this.state.stack}</pre>}
            <button
              type="button"
              className="primary"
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

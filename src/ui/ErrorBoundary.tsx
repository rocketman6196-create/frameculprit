import { Component, type ErrorInfo, type ReactNode } from "react";
import { logUiError, openLogsFolder } from "../lib/backend";
import { errorText, reported } from "../lib/errors";

type Props = {
  /** What stopped working, for the message: "This page", "FrameCulprit". */
  what: string;
  /** Changing this clears the error, so moving to another page recovers without a click. */
  resetKey?: string;
  children: ReactNode;
};

type State = { error: string | null; details: string; copied: boolean };

const NONE: State = { error: null, details: "", copied: false };

/** Catches a crash while drawing, so one broken card never blanks the whole window. */
export class ErrorBoundary extends Component<Props, State> {
  state: State = NONE;

  static getDerivedStateFromError(e: unknown): Partial<State> {
    return { error: errorText(e) };
  }

  componentDidCatch(e: unknown, info: ErrorInfo) {
    const stack = e instanceof Error && e.stack ? e.stack : errorText(e);
    const details = `${stack}\n${info.componentStack ?? ""}`.trim();
    this.setState({ details });
    logUiError(`${this.props.what} crashed: ${details}`);
  }

  componentDidUpdate(prev: Props) {
    if (this.state.error != null && prev.resetKey !== this.props.resetKey) this.setState(NONE);
  }

  render() {
    const { error, details, copied } = this.state;
    if (error == null) return this.props.children;
    return (
      <div className="crash" role="alert">
        <h2>{this.props.what} hit a problem</h2>
        <p>
          The rest of FrameCulprit is still running and your settings are safe. Try again; if it keeps happening, the
          details below help with a bug report.
        </p>
        <p className="crash-error">{error}</p>
        <div className="crash-actions">
          <button type="button" className="btn primary" onClick={() => this.setState(NONE)}>
            Try again
          </button>
          <button
            type="button"
            className="btn"
            onClick={() =>
              navigator.clipboard
                .writeText(details || error)
                .then(() => this.setState({ copied: true }))
                .catch(() => this.setState({ copied: false }))
            }
          >
            {copied ? "Copied" : "Copy details"}
          </button>
          <button type="button" className="btn" onClick={() => openLogsFolder().catch(reported)}>
            Open logs
          </button>
        </div>
      </div>
    );
  }
}

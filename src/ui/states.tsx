import type { ReactNode } from "react";

/** Nothing to show yet: says why, and what to do about it. `icon` names the kind of thing that will appear here. */
export function EmptyState({
  title,
  children,
  action,
  icon,
}: {
  title: string;
  children?: ReactNode;
  action?: ReactNode;
  icon?: ReactNode;
}) {
  return (
    <div className="state empty">
      {icon != null && (
        <span className="state-icon" aria-hidden="true">
          {icon}
        </span>
      )}
      <h3>{title}</h3>
      {children != null && <p>{children}</p>}
      {action}
    </div>
  );
}

/** Something couldn't be loaded: what, why, and a way to try again. */
export function ErrorState({ title, error, onRetry, busy }: { title: string; error: string; onRetry?: () => void; busy?: boolean }) {
  return (
    <div className="state error" role="alert">
      <h3>{title}</h3>
      <p className="state-detail">{error}</p>
      {onRetry && (
        <button type="button" className="btn small primary" disabled={busy} onClick={onRetry}>
          {busy ? "Trying…" : "Try again"}
        </button>
      )}
    </div>
  );
}

/** Grey bars where content is about to be. `label` is what a screen reader hears instead. */
export function Skeleton({ rows = 3, label = "Loading…", tall }: { rows?: number; label?: string; tall?: boolean }) {
  return (
    <div className={`skeleton ${tall ? "tall" : ""}`} role="status" aria-label={label}>
      {Array.from({ length: rows }, (_, i) => (
        <span key={i} />
      ))}
    </div>
  );
}

/** A titled block of a page: a group of settings, a list. */
export function Section({
  title,
  about,
  actions,
  children,
  className,
}: {
  title: string;
  about?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={`section ${className ?? ""}`}>
      <header className="section-head">
        <div>
          <h2>{title}</h2>
          {about != null && <p>{about}</p>}
        </div>
        {actions}
      </header>
      {children}
    </section>
  );
}

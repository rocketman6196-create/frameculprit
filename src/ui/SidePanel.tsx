import { useId, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { CloseIcon } from "./icons";
import { useModal } from "./useModal";

type Props = {
  title: string;
  onClose: () => void;
  children: ReactNode;
  /** Stays at the bottom while the body scrolls: the panel's Save button and its result. */
  footer?: ReactNode;
};

/** A panel that slides in from the right over the page, for editing one thing without leaving where you are. */
export function SidePanel({ title, onClose, children, footer }: Props) {
  const ref = useRef<HTMLElement>(null);
  const titleId = useId();
  useModal(ref, { onEscape: onClose });

  return createPortal(
    <>
      <div className="scrim panel-scrim" onClick={onClose} />
      <aside ref={ref} tabIndex={-1} className="panel" role="dialog" aria-modal="true" aria-labelledby={titleId}>
        <header className="panel-head">
          <h2 id={titleId}>{title}</h2>
          <button type="button" className="icon-btn" aria-label={`Close ${title.toLowerCase()}`} onClick={onClose}>
            <CloseIcon />
          </button>
        </header>
        <div className="panel-body">{children}</div>
        {footer && <footer className="panel-foot">{footer}</footer>}
      </aside>
    </>,
    document.body,
  );
}

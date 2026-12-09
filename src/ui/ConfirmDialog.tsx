import { useId, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useModal } from "./useModal";

type Props = {
  title: string;
  children: ReactNode;
  action: string;
  danger?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
};

/** A modal that must be answered. Cancel has focus first, so Enter never closes anything by accident. */
export function ConfirmDialog({ title, children, action, danger, onConfirm, onCancel }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const bodyId = useId();
  useModal(ref, { onEscape: onCancel, initial: cancelRef });

  // Rendered at the document root so a card's layout can never clip or reposition it.
  return createPortal(
    <>
      <div className="scrim dialog-scrim" onClick={onCancel} />
      <div ref={ref} tabIndex={-1} className="dialog" role="alertdialog" aria-modal="true" aria-labelledby={titleId} aria-describedby={bodyId}>
        <h2 id={titleId}>{title}</h2>
        <div id={bodyId} className="dialog-body">
          {children}
        </div>
        <div className="dialog-actions">
          <button ref={cancelRef} type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
          <button type="button" className={`btn ${danger ? "danger" : "primary"}`} onClick={onConfirm}>
            {action}
          </button>
        </div>
      </div>
    </>,
    document.body,
  );
}

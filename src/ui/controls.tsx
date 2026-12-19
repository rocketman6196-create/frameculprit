import { useId, useRef, useState, type ReactNode, type SelectHTMLAttributes } from "react";
import { nextIndex } from "../lib/nav";
import { CloseIcon } from "./icons";

type SwitchProps = {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  /** The switch's name for a screen reader: its own label, or the id of the text that labels it. */
  label?: string;
  labelledBy?: string;
  describedBy?: string;
};

export function Switch({ checked, onChange, disabled, label, labelledBy, describedBy }: SwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      className="switch"
      aria-checked={checked}
      aria-label={label}
      aria-labelledby={labelledBy}
      aria-describedby={describedBy}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    />
  );
}

/** A setting you turn on or off: its name, what it does, and the switch. The name and text label the switch. */
export function ToggleRow({
  title,
  children,
  checked,
  onChange,
  disabled,
}: {
  title: string;
  /** What turning it on does, in a sentence or two. */
  children?: ReactNode;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}) {
  const titleId = useId();
  const textId = useId();
  return (
    <div className="toggle-row">
      <div>
        <div id={titleId} className="toggle-title">
          {title}
        </div>
        {children != null && <p id={textId}>{children}</p>}
      </div>
      <Switch checked={checked} onChange={onChange} disabled={disabled} labelledBy={titleId} describedBy={children != null ? textId : undefined} />
    </div>
  );
}

/** One choice out of a few, shown side by side. Arrow keys move the choice, as in a group of radio buttons. */
export function Segmented<T extends string>({
  options,
  value,
  onChange,
  label,
  disabled,
}: {
  options: { value: T; label: string }[];
  value: T;
  onChange: (v: T) => void;
  label: string;
  disabled?: boolean;
}) {
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);
  const current = Math.max(
    0,
    options.findIndex((o) => o.value === value),
  );
  return (
    <div className="seg" role="radiogroup" aria-label={label} aria-disabled={disabled || undefined}>
      {options.map((o, i) => (
        <button
          key={o.value}
          ref={(el) => {
            buttons.current[i] = el;
          }}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          // One tab stop for the group; the arrows move inside it.
          tabIndex={i === current ? 0 : -1}
          disabled={disabled}
          onClick={() => onChange(o.value)}
          onKeyDown={(e) => {
            const to = nextIndex(e.key, i, options.length);
            const option = to == null ? undefined : options[to];
            if (to == null || !option) return;
            e.preventDefault();
            onChange(option.value);
            buttons.current[to]?.focus();
          }}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** A slider with its name, the value it stands for and a line of advice. */
export function Range(props: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  /** The value as the user reads it: "220 W (88%)". */
  shown: string;
  hint: string;
  disabled?: boolean;
  onChange: (v: number) => void;
}) {
  // Two sliders can share a label (every fan has a "Speed"), so the id never comes from it.
  const id = useId();
  const hintId = useId();
  return (
    <div className="range-row">
      <div className="range-head">
        <label htmlFor={id}>{props.label}</label>
        <span className="mono">{props.shown}</span>
      </div>
      <input
        id={id}
        type="range"
        min={props.min}
        max={props.max}
        step={props.step}
        value={props.value}
        disabled={props.disabled}
        aria-valuetext={props.shown}
        aria-describedby={hintId}
        onChange={(e) => props.onChange(Number(e.target.value))}
      />
      <p id={hintId}>{props.hint}</p>
    </div>
  );
}

export function Select({ className, children, ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select {...rest} className={`input select ${className ?? ""}`}>
      {children}
    </select>
  );
}

/** A list of names (processes) with a field to add one and a button on each to remove it. */
export function ChipListEditor({
  items,
  onChange,
  label,
  placeholder,
  addLabel = "Add",
  removeLabel = (item) => `Remove ${item}`,
  suggestionsId,
  emptyText,
}: {
  items: string[];
  onChange: (items: string[]) => void;
  /** What the field adds to, for a screen reader. */
  label: string;
  placeholder: string;
  addLabel?: string;
  removeLabel?: (item: string) => string;
  /** The id of a `<datalist>` with suggestions. */
  suggestionsId?: string;
  emptyText?: string;
}) {
  const [text, setText] = useState("");
  const add = () => {
    const t = text.trim();
    // The same name in another case is the same process.
    if (t && !items.some((i) => i.toLowerCase() === t.toLowerCase())) onChange([...items, t]);
    setText("");
  };
  return (
    <>
      {items.length > 0 ? (
        <ul className="chip-list">
          {items.map((item) => (
            <li key={item.toLowerCase()}>
              <span className="mono">{item}</span>
              <button type="button" aria-label={removeLabel(item)} onClick={() => onChange(items.filter((x) => x !== item))}>
                <CloseIcon />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        emptyText && <p className="muted">{emptyText}</p>
      )}
      <form
        className="add-form"
        onSubmit={(e) => {
          e.preventDefault();
          add();
        }}
      >
        <input className="input" list={suggestionsId} placeholder={placeholder} aria-label={label} value={text} spellCheck={false} onChange={(e) => setText(e.target.value)} />
        <button type="submit" className="btn small" disabled={!text.trim()}>
          {addLabel}
        </button>
      </form>
    </>
  );
}

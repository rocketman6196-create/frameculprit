import { useState, type ChangeEvent, type InputHTMLAttributes, type KeyboardEvent } from "react";
import { INVALID, parseNumber, parseText, type NumberRule } from "../lib/draft";

type Codec<T> = {
  format: (value: T) => string;
  /** The value the text stands for, or `INVALID` to go back to what the field showed before. */
  parse: (text: string) => T | typeof INVALID;
};

/**
 * A field that keeps what is being typed to itself and hands over a value only on blur or Enter (Escape puts the
 * old value back). Saving on every keystroke would store "8" on the way to "85", and the answer to that save would
 * then overwrite what the user is still typing.
 */
export function useDraftField<T>(value: T, commit: (value: T) => void, codec: Codec<T>) {
  const [draft, setDraft] = useState<string | null>(null);

  const finish = () => {
    if (draft == null) return;
    const parsed = codec.parse(draft);
    setDraft(null);
    if (parsed !== INVALID && !Object.is(parsed, value)) commit(parsed);
  };

  return {
    value: draft ?? codec.format(value),
    onChange: (e: ChangeEvent<HTMLInputElement>) => setDraft(e.target.value),
    onBlur: finish,
    onKeyDown: (e: KeyboardEvent<HTMLInputElement>) => {
      if (e.key === "Enter") {
        finish();
      } else if (e.key === "Escape" && draft != null) {
        // Only undoes the typing; a second Escape closes whatever the field is in.
        e.stopPropagation();
        e.nativeEvent.stopImmediatePropagation();
        setDraft(null);
      }
    },
  };
}

type FieldProps = Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange" | "onBlur" | "onKeyDown" | "type" | "min" | "max">;

/** A number that is saved when you leave the field or press Enter. Out-of-range values snap into range. */
export function NumberField({
  value,
  onCommit,
  className,
  ...rule
}: FieldProps & NumberRule & { value: number | null; onCommit: (value: number | null) => void }) {
  const { min, max, integer, optional, ...rest } = rule;
  const field = useDraftField<number | null>(value, onCommit, {
    format: (v) => (v == null ? "" : String(v)),
    parse: (text) => parseNumber(text, { min, max, integer, optional }),
  });
  return <input {...rest} {...field} className={`input ${className ?? ""}`} type="text" inputMode={integer === false ? "decimal" : "numeric"} />;
}

/** Free text that is saved when you leave the field or press Enter; empty means none. */
export function TextField({
  value,
  onCommit,
  className,
  ...rest
}: FieldProps & { value: string | null; onCommit: (value: string | null) => void }) {
  const field = useDraftField<string | null>(value, onCommit, { format: (v) => v ?? "", parse: parseText });
  return <input {...rest} {...field} className={`input ${className ?? ""}`} type="text" spellCheck={false} />;
}

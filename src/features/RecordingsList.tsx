import { useCallback, useEffect, useState } from "react";
import type { RecordingFile } from "../bindings/RecordingFile";
import { deleteRecording, listRecordings, openRecording, revealClips, revealRecording } from "../lib/backend";
import { errorText } from "../lib/errors";
import { KIND_LABEL, clipLength, fileSize } from "../lib/recordings";
import { when } from "../lib/sessions";
import { useStore } from "../lib/store";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { EmptyState, ErrorState, Skeleton } from "../ui/states";
import { RecordIcon } from "../ui/icons";

/** The recordings and replay clips in the clips folder, newest first, to play, find or delete. */
export function RecordingsList() {
  // A clip saved, or a recording started or stopped, changes the folder: read it again then.
  const lastSaved = useStore((s) => s.snapshot?.clips.lastSaved ?? null);
  const recording = useStore((s) => s.snapshot?.clips.recording ?? false);
  const [list, setList] = useState<RecordingFile[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  /** What a button couldn't do (the file is gone, no player, a file in use). */
  const [problem, setProblem] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<RecordingFile | null>(null);

  const load = useCallback(() => {
    let live = true;
    setLoading(true);
    listRecordings()
      .then((l) => {
        if (!live) return;
        setList(l);
        setError(null);
      })
      .catch((e) => live && setError(errorText(e)))
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => load(), [lastSaved, recording, load]);

  const act = (p: Promise<void>, after?: () => void) => {
    setProblem(null);
    p.then(after, (e) => setProblem(errorText(e)));
  };

  if (error && !list) return <ErrorState title="The recordings couldn't be listed" error={error} onRetry={load} busy={loading} />;
  if (!list) return <Skeleton rows={4} tall label="Loading the recordings…" />;

  if (list.length === 0) {
    return (
      <EmptyState title="No recordings yet" icon={<RecordIcon />}>
        Press Record at the top of the window while a game runs, or turn on instant replay on the Recording page and
        save the last seconds with its hotkey. They're listed here.
      </EmptyState>
    );
  }

  const describe = (r: RecordingFile) => `${r.game} ${KIND_LABEL[r.kind].toLowerCase()}, ${when(r.savedMs)}`;

  return (
    <>
      <div className="toolbar">
        <span className="muted grow">
          {list.length} {list.length === 1 ? "file" : "files"}, {fileSize(list.reduce((n, r) => n + r.bytes, 0))}
        </span>
        <button type="button" className="btn small" onClick={() => act(revealClips())}>
          Open folder
        </button>
      </div>

      {(problem ?? error) && (
        <p className="c-warn" role="alert">
          {problem ?? `The list couldn't be refreshed, so it may be out of date. ${error}`}
        </p>
      )}

      <ul className="rec-list">
        {list.map((r) => (
          <li key={r.name}>
            <span className="h-game">
              <b>{r.game}</b>
              <span className="pill-tag">{KIND_LABEL[r.kind]}</span>
            </span>
            <span className="h-when">{when(r.savedMs)}</span>
            <span className="h-length mono" title={r.durationS == null ? "Still being written, or the file is damaged" : undefined}>
              {r.durationS == null ? "—" : clipLength(r.durationS)}
            </span>
            <span className="h-num mono">{fileSize(r.bytes)}</span>
            <span className="rec-actions">
              <button type="button" className="btn small primary" aria-label={`Play ${describe(r)}`} onClick={() => act(openRecording(r.name))}>
                Play
              </button>
              <button type="button" className="btn small" aria-label={`Show ${describe(r)} in its folder`} onClick={() => act(revealRecording(r.name))}>
                Show in folder
              </button>
              <button type="button" className="btn small" aria-label={`Delete ${describe(r)}`} onClick={() => setConfirm(r)}>
                Delete
              </button>
            </span>
          </li>
        ))}
      </ul>

      {confirm && (
        <ConfirmDialog
          title="Delete this recording?"
          action="Delete"
          danger
          onCancel={() => setConfirm(null)}
          onConfirm={() => {
            const r = confirm;
            setConfirm(null);
            act(deleteRecording(r.name), load);
          }}
        >
          <p>
            {describe(confirm)} ({fileSize(confirm.bytes)}). It goes to the Recycle Bin, so you can still get it back from
            there.
          </p>
        </ConfirmDialog>
      )}
    </>
  );
}

import { useEffect } from "react";
import { boot, shutdown } from "./lib/boot";
import { useStore } from "./lib/store";
import { BootScreen } from "./shell/BootScreen";
import { Shell } from "./shell/Shell";
import { ErrorBoundary } from "./ui/ErrorBoundary";
import { Toaster } from "./ui/Toaster";

export default function App() {
  const state = useStore((s) => s.boot);

  useEffect(() => {
    void boot();
    return shutdown;
  }, []);

  return (
    <ErrorBoundary what="FrameCulprit">
      {state.status === "ready" ? <Shell /> : <BootScreen state={state} />}
      <Toaster />
    </ErrorBoundary>
  );
}

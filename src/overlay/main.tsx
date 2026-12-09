import React from "react";
import ReactDOM from "react-dom/client";
import { Overlay } from "./Overlay";
import "../styles/fonts";
import "../styles/tokens.css";
import "./overlay.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Overlay />
  </React.StrictMode>,
);

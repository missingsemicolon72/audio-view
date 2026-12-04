import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ControlApp } from "./ControlApp";
import "./control.css";

const root = document.getElementById("root");
if (root === null) throw new Error("#root is missing from control.html");
createRoot(root).render(
  <StrictMode>
    <ControlApp />
  </StrictMode>,
);

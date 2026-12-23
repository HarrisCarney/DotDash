import { createRoot } from "react-dom/client";

import { App } from "./app";
import "./index.css";

document.addEventListener("contextmenu", (e) => e.preventDefault());
createRoot(document.getElementById("root")!).render(<App />);

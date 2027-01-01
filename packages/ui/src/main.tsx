import { Client } from "@osint/client";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";

// Picks the transport. Everything else only knows the client interface.
async function connect(): Promise<Client> {
  if (!("__TAURI_INTERNALS__" in window)) return new Client((await import("@osint/client/mock")).mock);
  const { shell, tauri } = await import("@osint/client/tauri");
  return new Client(tauri, shell);
}

const client = await connect();
const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <App client={client} />
    </StrictMode>
  );
}

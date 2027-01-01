import { invoke } from "@tauri-apps/api/core";
import type { Shell, Transport } from "./index";

export const tauri: Transport = (request) => invoke("call", { request });
export const shell: Shell = {
  openPage: (source, input, page) => invoke("open_page", { source, input, page }),
  openClaim: (claim) => invoke("open_claim", { claim }),
  openCredit: () => invoke("open_credit"),
  openReleases: () => invoke("open_releases"),
  keepOpen: (on) => invoke("keep_open", { on }),
  close: () => invoke("close_window"),
  onClose: (does) => addEventListener("close-asked", does)
};

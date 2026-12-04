// LOA Logs services that have no Aion2 counterpart yet. Their UI stays in the tree so it
// can be switched on once Neha has its own site, but it must never reach Lost Ark servers.
export const nehaFeatures: Record<"characterProfiles" | "logUpload" | "liveShare" | "changelog", boolean> = {
  characterProfiles: false,
  logUpload: false,
  liveShare: false,
  // The bundled changelog is still LOA Logs' release history.
  changelog: false
};

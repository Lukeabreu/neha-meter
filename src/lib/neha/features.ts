// LOA Logs services that have no Aion2 counterpart yet. Their UI stays in the tree so it
// can be switched on once Neha has its own site, but it must never reach Lost Ark servers.
// The last three are commands the backend does not register: calling them only logs an error.
export const nehaFeatures: Record<
  "characterProfiles" | "logUpload" | "liveShare" | "changelog" | "personalBest" | "startOnBoot" | "windowBlur",
  boolean
> = {
  characterProfiles: false,
  logUpload: false,
  liveShare: false,
  // The bundled changelog is still LOA Logs' release history.
  changelog: false,
  personalBest: false,
  startOnBoot: false,
  windowBlur: false
};

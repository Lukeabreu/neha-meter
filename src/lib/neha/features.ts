// LOA Logs services that have no Aion2 counterpart yet. Their UI stays in the tree so it
// can be switched on once Neha has its own site, but it must never reach Lost Ark servers.
// From personalBest on, these are commands the backend does not register: calling them only logs an error.
export const nehaFeatures: Record<
  | "characterProfiles"
  | "logUpload"
  | "liveShare"
  | "changelog"
  | "personalBest"
  | "startOnBoot"
  | "windowBlur"
  | "captureDriver"
  | "savedFights",
  boolean
> = {
  characterProfiles: false,
  logUpload: false,
  liveShare: false,
  // The bundled changelog is still LOA Logs' release history.
  changelog: false,
  personalBest: false,
  startOnBoot: false,
  windowBlur: false,
  // Stopping and removing the capture driver before a restart.
  captureDriver: false,
  // The store of finished fights: the list, a fight's detail, favorites, the delete tools
  // and the database section.
  savedFights: true
};

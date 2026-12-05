// Services inherited with this UI that have no AION 2 counterpart yet. Their UI stays in the tree
// so it can be switched on later, but it must never reach the servers of another game.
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
  | "statistics"
  | "appUpdate"
  | "screenshot"
  | "savedFights",
  boolean
> = {
  characterProfiles: false,
  logUpload: false,
  liveShare: false,
  // Under this app's own entries the bundled changelog still holds the inherited release history.
  changelog: false,
  personalBest: false,
  startOnBoot: false,
  windowBlur: false,
  // Stopping and removing the capture driver before a restart.
  captureDriver: false,
  // The Stats pages: a character's statistics and the raid progression.
  statistics: false,
  // Looking for a new version and installing it from inside the app.
  appUpdate: false,
  // Copying a picture of the table to the clipboard: the backend has no clipboard plugin.
  screenshot: false,
  // The store of finished fights: the list, a fight's detail, favorites, the delete tools
  // and the database section.
  savedFights: true
};

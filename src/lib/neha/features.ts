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
  | "savedFights"
  | "buffCredit"
  | "unbuffedDamage"
  | "incapacitation"
  | "counters"
  | "skillInterrupts"
  | "castLog"
  | "parties"
  | "buffs"
  | "bossHpBars"
  | "capturePort"
  | "launchWindows",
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
  savedFights: true,
  // From here on, settings whose data the backend does not send. Their columns and rendering
  // stay in place; only the options are off the settings page.
  // Damage a player's buffs added to others, and the damage others' buffs added to them.
  buffCredit: false,
  // Damage a player would have dealt without the support's buffs.
  unbuffedDamage: false,
  // Time spent knocked down, stunned or grabbed.
  incapacitation: false,
  counters: false,
  // Skill casts cancelled by crowd control.
  skillInterrupts: false,
  // Each cast with its hits, which the adjusted crit rate and the max per cast need.
  castLog: false,
  // Which party each player is in.
  parties: false,
  // The buffs and debuffs on each player.
  buffs: false,
  // How many health bars a boss has.
  bossHpBars: false,
  // The capture always picks its own port.
  capturePort: false,
  // Which windows open at launch is up to the backend.
  launchWindows: false
};

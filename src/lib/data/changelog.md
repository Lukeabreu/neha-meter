<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.12
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### BUG FIXES

- party and raid combat power now follows roster and member updates, so a participant who finishes loading with a higher CP no longer keeps the initial value

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.11
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### BUG FIXES

- Locked Mode and Clickthrough now have permission to disable native window resizing, removing the remaining Windows resize frame until unlocked

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.10
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### BUG FIXES

- a killed boss clears from the live meter after 30 seconds without a new target; killing an ordinary monster clears a non-boss encounter at once
- killing an add during a boss fight preserves the encounter, its start time and all boss-only metrics when switching back to the boss
- Past Encounters shows class-coloured damage bars on player rows again
- Locked Mode removes the header and footer borders and backgrounds, and disables native window resizing until unlocked; Clickthrough also disables resizing

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.9
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### BUG FIXES

- Locked Mode removes the outer frame completely; only the header and footer keep their own rounded borders
- FPS collection uses a dedicated PresentMon session and replaces a stale Neha capture instead of competing with another PresentMon session
- character energy no longer waits for the local actor to be identified, so its contents ticket reaches the footer immediately and cannot be dropped from the initial combat queue

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.8
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### NEW

- event timers: Shugo Festival, Spacetime Rift, Dimensional Invasion, Arena of Tactics and the daily reset now appear in the footer with the event icons, colours, glow and opening animation used by LOXIN; hover them to see every visible event and its exact status
- settings, Meter, Event Timers: show or hide each event, choose the region, show every countdown, or only show events shortly before they open
- sound alerts: play a chime when an event opens and at the daily reset. Settings, Meter, Sound Alerts has six sounds, volume, a 1–5 minute heads-up and Play while tabbed out; use Play to preview the selected sound
- the footer stays visible in Locked Mode with a rounded glass surface, working tabs, event timers and status pills. Ping and FPS use green, yellow or red according to the measurement; character energy and its bonus share one pill, with the base value in white and the bonus in blue
- browser QA: `npm run qa:live` opens a local live meter with players, a boss, events and status presets; the live settings page is available at `/settings`, and changes to the interface or mock reload automatically
- the boss HP bar is taller, and the damage and DPS values and column headings use a more compact font

#### BUG FIXES AND IMPROVEMENTS

- a killed boss stays on the meter after its result is saved and does not time out; the next boss fight starts with a clean meter, while ordinary monster encounters clear after 30 seconds without combat
- monsters attacked during a boss fight no longer replace the boss result or add their damage-only time to boss-only DPS; each player's DPS uses their boss damage over their own boss-activity time, and the party total uses the party's combined boss-activity time
- Locked Mode no longer leaves sort underlines, self-row accents, damage-bar edges or stray frame borders around the meter
- settings columns such as Crit and Stagger are visible again in the detailed live table; with only damage, DPS and damage share enabled, the compact LOXIN-style list remains

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.6
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### NEW

- meter tabs: PARTY, SELF, TANK, BOSS and DETAILS now show the fight: effects with uptime and caster, healing by skill and healing received, damage taken by enemy skill with barriers, what the enemies did and the effects on the boss, and each death with the hits before it; Ctrl+Shift+1 to 6 switch the meter's tabs from anywhere (change or clear them in Settings, Shortcuts)
- buff credit: rDPS, nDPS, rDMG, nDMG, rCon%, a skill's nDMG and nDPS, and Incapacitated Time are in the settings again and show real numbers, with a * on a number that partly rests on a buff with no confirmed value yet; PARTY and SELF show who gave how much to whom through which effect, TANK names each barrier's caster and the time under control, BOSS lists the interrupted enemy casts, and SELF shows how your casts ended
- settings, General: Show Details is now on, also for installs that had it off, since the DETAILS tab shows every player's deaths and not only your own character; turning it off later sticks
- updates: the meter now finds new versions by itself, at startup and every 15 minutes, and installs them from inside the app through a signed installer; a check that fails now says so instead of "no update available"
- settings, Meter: Pin Me to Top lists your own row first, Dim Dead Players fades the row of a player who is dead, Full Numbers shows damage and DPS as 141,645 instead of 141.6k, Max Rows limits how many players the meter lists (your own row always stays), and Meter Opacity sets how see-through the meter is; each applies to the live and the mini meter as soon as you change it
- settings, Meter: Show Rank Numbers, Show Only My Damage, First Place at the Bottom, Focus Mode (hides the header, boss bar and tabs during a fight), Minimal Meter (only the rows), Background (how dark the background is, text and bars stay solid), Locked Opacity (how see-through the meter is while clicks pass through it), Meter Font and Row Height
- live meter: a Copy button in the header copies the list on screen as text, ready to paste in a chat: the DPS list, a player's skills, the healing on PARTY, the damage taken on TANK or the enemy skills on BOSS, every row with its value and share (Settings, Meter: Copy Button)
- settings, Meter: Only Show During Combat shows the live and the mini meter only during a fight and hides them 10 s after it ends; off unless you turn it on
- the meter, the logs and the window icon now show the Neha Meter icon
- skill breakdown: an Evaded % column shows how many of a skill's hits the target evaded
- a new meter starts with the columns most AION 2 meters show: DPS and the damage share, with crit, perfect and front or back attack columns off until you turn them on; the skill breakdown now shows average damage, multi-hit and DoT by default. Settings you already changed stay as they are

#### BUG FIXES

- the settings page no longer offers options that could do nothing in AION 2: uDMG, uDPS, Contribution %, Counters, Skill Interrupts, the adjusted crit rate, the party splits, the buff options and the Buffs tab, the boss HP bar count, Start with Windows, Hide Logo in Screenshot, Auto Port Selection, Experimental Features, background blur, Hide Meter on Launch and Hide Logs on Launch; they come back when the meter has the data or the command behind them
- Auto Show/Hide waited the Hide Delay in milliseconds instead of seconds in the live meter, so it hid the meter at once
- Auto Show/Hide never hid the live meter after a fight: it waited for the meter to hold no fight at all, which never happens. It now hides it the Hide Delay after the fight ends, as the mini meter does
- Locked Opacity did not apply when Clickthrough was turned on from the meter's menu
- restoring the meter from the tray now tells the meter that Clickthrough is off, so Locked Opacity stops applying at once
- turning Always on Top off now lasts after a restart
- the mini meter's Boss HP option is named for what it does: show the boss's name and health

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.5
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### NEW

- skill table: new Perfect, Double and Parried columns show how many of a skill's direct hits were perfect, dealt double damage, or were parried or blocked by the target; hover a value for the count
- skill table: Multi-hit, Extra hits and DoT columns can be turned on in the settings, and the Hits value shows DoT ticks and evaded hits when you hover it
- player list: a Perfect column next to Crit, and Double and HPS columns that can be turned on in the settings; HPS stays hidden when nobody healed
- mini meter: the player info can show crit / perfect / double instead of the damage share
- class colours now default to the ones the game uses on its party frames; a colour you picked yourself stays, and names and numbers on the bars have a dark edge so they stay readable on the brighter colours
- the DPS and damage share numbers now glide to each new value instead of jumping between hits; sorting and bars still follow the exact numbers
- Training Scarecrow runs: your first hit on a Training Scarecrow starts a timed run of 1, 2, 3 or 5 minutes, or without a limit. The meter and the mini meter show the time with a progress bar, your DPS and your pace against your best run, and at the end the change against your best and your previous run, a New best mark, and whether the run was clean or another player buffed you. Give a run a label in the meter, open the panel before a run from the meter menu (Scarecrow), and choose the length or turn the runs off in the settings under Meter, Scarecrow runs
- the boss bar shows the dungeon and the difficulty next to the boss name when the meter knows them, and so does the log header
- a healer who dealt no damage now has a row in the player list and the mini meter: the damage columns show a dash, the HPS column shows by itself for them, and they stay out of the damage share
- Past Encounters now lists your saved fights: boss fights and Training Scarecrow runs are saved automatically, fights on regular monsters are not. Each row shows the boss with its dungeon and difficulty, the result (Kill, or Wipe with the health the boss had left), the party, your DPS, the duration and the date, and a star to mark a favorite. Filter by all fights, bosses only or training dummy, kills, favorites, boss, character or a name search; the list says how many fights Minimum Encounter Duration and Show Raids Only hide. Opening a fight shows the same damage table and skill breakdown as the meter, and Open Recent Log in the meter opens the newest saved fight
- the "no game connection" notice in the meter now shows only while the meter really sees no AION 2 connection, sits above the player rows instead of over them, and the message about an unknown character now says it is known after the next map load

#### BUG FIXES

- the settings for the support buff columns, which had nothing to show, are replaced by the new ones
- the meter no longer writes "Command not found" errors to the log for personal best, window blur and start with Windows, which are not available yet
- with other players shown, the boss, monsters and summons no longer get a row of their own in the player list
- the Stats page, the update check, the screenshot button and the ping booster compatibility setting are hidden for now: none of them had anything behind it yet, and each one only led to an error or an empty page

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.4
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### NEW

- the meter now reads the game through a ping booster
- a fight opens when the boss enters combat and closes when it leaves combat, and a wipe closes the fight at once
- deaths: a dead player is marked in the list, and the Deaths and Dead columns show how many times and for how long
- stagger: a new column shows how much of the boss's stagger gauge each player took, and the boss bar shows what is left of the gauge, when it is locked and when it is broken (new Show Boss Stagger setting)
- Combat Power is shown next to the player's name, and in full when you hover it
- the map name is shown where the boss would be when there is no boss, and when you hover the boss name
- the Diagnostics tab lists traffic that arrives through a ping booster as well

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.3
  </div>
</div>

#### BUG FIXES

- the meter no longer shows an error at the first hit on a training dummy, or in a fight that starts before your character is identified
- people outside your party are no longer counted in the first seconds after the app opens
- a summon's damage counts for its owner instead of showing as a player
- the error page now says what failed

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v0.1.2
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### NEW

- the boss header shows the party's recent DPS on the boss next to the fight DPS
- enrage countdown in the header: green when the boss dies first at the current pace, red when it is too slow, `~` when the timer is an estimate
- time to kill now uses the recent pace on the boss
- skill table: Casts and Casts/min are on by default, and a new Interval column shows the average seconds between uses
- new setting to show the crit rate without guaranteed crits; skills that always crit are marked
- a warning icon appears in the header when packets were lost during a fight
- new Diagnostics tab in the settings with the capture counters

---

<div class="rounded-md flex space-x-2 items-center">
  <div class="text-lg font-semibold text-white">
    v1.54.3 - November 26h, 2026
  </div>
  <div class="bg-accent-500 px-2 font-medium rounded-md text-white">
    New
  </div>
</div>

#### P.S. If you see any of us in town or raid, feel free to drop an honor!

- **Snowving** on Vairgrys
- **Administrator** on Elpon
- **Poont** on Arcturus

### Note: ExitLag users must check the ExitLag Compatibility setting

#### BUG FIXES AND IMPROVEMENTS

- more speculative fixes for debuffs not applying to party members

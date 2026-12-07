export type AlertSound = "wood" | "bell" | "shimmer" | "ping" | "pluck" | "found";

type Note = { frequency: number; duration: number; delay?: number; type?: OscillatorType };

const notes: Record<AlertSound, Note[]> = {
  wood: [{ frequency: 190, duration: 0.18, type: "triangle" }],
  bell: [
    { frequency: 880, duration: 1.1 },
    { frequency: 1320, duration: 0.9, delay: 0.04 }
  ],
  shimmer: [
    { frequency: 1046.5, duration: 0.7 },
    { frequency: 1318.5, duration: 0.75, delay: 0.08 },
    { frequency: 1568, duration: 0.8, delay: 0.16 }
  ],
  ping: [{ frequency: 1568, duration: 0.45 }],
  pluck: [{ frequency: 659.25, duration: 0.32, type: "triangle" }],
  found: [
    { frequency: 523.25, duration: 0.45 },
    { frequency: 659.25, duration: 0.5, delay: 0.1 },
    { frequency: 783.99, duration: 0.65, delay: 0.2 }
  ]
};

let context: AudioContext | undefined;

export async function playChime(volume = 50, warn = false, sound: AlertSound = "wood") {
  if (volume <= 0 || typeof window === "undefined") return;
  context ??= new AudioContext();
  if (context.state === "suspended") await context.resume();
  const start = context.currentTime + 0.01;
  const gainAmount = Math.min(100, Math.max(0, volume)) / 100 * 0.16;
  const sequence = notes[sound].flatMap((note) =>
    warn
      ? [note, { ...note, frequency: note.frequency * 0.85, delay: (note.delay ?? 0) + 0.16 }]
      : [note]
  );
  for (const note of sequence) {
    const oscillator = context.createOscillator();
    const gain = context.createGain();
    const at = start + (note.delay ?? 0);
    oscillator.type = note.type ?? "sine";
    oscillator.frequency.setValueAtTime(note.frequency, at);
    gain.gain.setValueAtTime(0.0001, at);
    gain.gain.exponentialRampToValueAtTime(gainAmount, at + 0.015);
    gain.gain.exponentialRampToValueAtTime(0.0001, at + note.duration);
    oscillator.connect(gain);
    gain.connect(context.destination);
    oscillator.start(at);
    oscillator.stop(at + note.duration + 0.02);
  }
}

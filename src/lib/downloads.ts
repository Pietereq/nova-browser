// Formatting helpers for the downloads panel (D-024). Pure, so they are unit-tested.

/** The file name of a Windows or POSIX path. */
export function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** 1536 → "1,5 KB" (Polish decimal comma, one decimal below 10). */
export function formatBytes(n: number): string {
  let v = Math.max(0, n);
  let u = 0;
  while (v >= 1024 && u < UNITS.length - 1) {
    v /= 1024;
    u++;
  }
  const digits = u === 0 || v >= 10 ? 0 : 1;
  return `${v.toFixed(digits).replace(".", ",")} ${UNITS[u]}`;
}

/** Remaining time from a speed in bytes per second: "12 s", "3 min", "1 godz. 5 min". */
export function formatEta(remaining: number, speed: number): string | null {
  if (speed <= 0 || remaining <= 0) return null;
  const s = Math.ceil(remaining / speed);
  if (s < 60) return `${s} s`;
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min`;
  return `${Math.floor(m / 60)} godz. ${m % 60} min`;
}

const REASONS: Record<string, string> = {
  network: "Błąd sieci",
  server: "Serwer odrzucił pobieranie",
  file: "Nie udało się zapisać pliku",
  blocked: "Zablokowane przez zabezpieczenia",
  shutdown: "Przerwane przy zamknięciu",
  crashed: "Przerwane przez awarię",
  other: "Nieudane",
  none: "Nieudane",
};

export function reasonText(reason: string): string {
  return REASONS[reason] ?? "Nieudane";
}

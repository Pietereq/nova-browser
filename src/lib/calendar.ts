// Month grid for the calendar card of the new tab page (D-028): weeks start on Monday, as in Poland.

export type Day = { date: number; inMonth: boolean; today: boolean };

/** Whole weeks (Monday first) covering the month of `today`, with the days of the neighbouring months. */
export function monthGrid(today: Date): Day[] {
  const first = new Date(today.getFullYear(), today.getMonth(), 1);
  const start = new Date(first);
  start.setDate(1 - ((first.getDay() + 6) % 7)); // back to Monday
  const days: Day[] = [];
  for (let d = new Date(start); ; d.setDate(d.getDate() + 1)) {
    const inMonth = d.getMonth() === today.getMonth();
    if (!inMonth && days.length % 7 === 0 && d > first) break;
    days.push({ date: d.getDate(), inMonth, today: inMonth && d.getDate() === today.getDate() });
  }
  return days;
}

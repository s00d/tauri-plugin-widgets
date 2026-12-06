import type { WidgetConfig, WidgetElement } from "tauri-plugin-widgets-api";
import type { PresetDef } from "./types";

const WEEKDAY_SHORT = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;

function mondayFirstWeekdayIndex(jsDay: number): number {
  // JS Date: Sunday=0..Saturday=6, we need Monday=0..Sunday=6
  return (jsDay + 6) % 7;
}

function buildMonthGrid(baseDate: Date): Array<Array<number | null>> {
  const year = baseDate.getFullYear();
  const month = baseDate.getMonth();
  const first = new Date(year, month, 1);
  const daysInMonth = new Date(year, month + 1, 0).getDate();
  const startCol = mondayFirstWeekdayIndex(first.getDay());

  const cells: Array<number | null> = [];
  for (let i = 0; i < startCol; i++) cells.push(null);
  for (let day = 1; day <= daysInMonth; day++) cells.push(day);
  while (cells.length < 42) cells.push(null); // always 6 rows

  const rows: Array<Array<number | null>> = [];
  for (let i = 0; i < 42; i += 7) rows.push(cells.slice(i, i + 7));
  return rows;
}

function dayCell(day: number | null, today: number, pad: number): WidgetElement {
  const isToday = day === today;
  return {
    type: "container",
    flex: 1,
    contentAlignment: "center",
    padding: pad,
    cornerRadius: 8,
    background: isToday ? { light: "#e11d48", dark: "#be123c" } : { light: "#f8fafc", dark: "#1e293b" },
    children: [
      {
        type: "text",
        content: day == null ? "" : String(day),
        fontSize: 12,
        fontWeight: isToday ? "bold" : "regular",
        color: isToday ? { light: "#ffffff", dark: "#ffffff" } : { light: "#0f172a", dark: "#e2e8f0" },
        alignment: "center",
      },
    ],
  };
}

function weekRow(days: Array<number | null>, today: number, pad = 4): WidgetElement {
  return {
    type: "hstack",
    spacing: pad === 4 ? 4 : 2,
    children: days.map((d) => dayCell(d, today, pad)),
  };
}

function layouts(now: Date): Pick<WidgetConfig, "small" | "medium" | "large"> {
  const day = now.getDate();
  const monthLong = now.toLocaleDateString("en-US", { month: "long" });
  const yearMonth = now.toLocaleDateString("en-US", { month: "long", year: "numeric" });
  const monthGrid = buildMonthGrid(now);

  const weekdayHeader: WidgetElement = {
    type: "hstack",
    spacing: 4,
    children: WEEKDAY_SHORT.map((name) => ({
      type: "container",
      flex: 1,
      children: [
        {
          type: "text",
          content: name,
          fontSize: 10,
          fontWeight: "semibold",
          color: { light: "#64748b", dark: "#94a3b8" },
          alignment: "center",
        },
      ],
    })),
  };

  const weekRows = monthGrid.map((row) => weekRow(row, day));
  // Tap the month title: month view <-> this week only, in the widget (`state.cal_w`).
  const thisWeek = monthGrid.findIndex((r) => r.includes(day));
  const monthOnly = { not: { path: "state.cal_w", eq: true } } as const;
  const rows = weekRows.map((r, i) => (i === thisWeek ? r : ({ ...r, when: monthOnly } as WidgetElement)));
  const title = (fontSize: number): WidgetElement => ({
    type: "link", set: { cal_w: "$toggle" }, children: [
      { type: "text", content: yearMonth, fontSize, fontWeight: "bold", color: { light: "#0f172a", dark: "#f8fafc" }, alignment: "center" },
    ],
  });

  const smallCaption: WidgetElement = {
    type: "text",
    content: `Today: ${day} ${monthLong}`,
    fontSize: 12,
    color: { light: "#64748b", dark: "#94a3b8" },
    alignment: "center",
  };

  // Small and medium have room for a few weeks: this one and the next (the next two on
  // medium) in the month view, this week alone in the week view.
  const compact = (count: number): WidgetElement[] => monthGrid.flatMap((r, i) => {
    if (i === thisWeek) return [weekRow(r, day, 2)];
    if (i > thisWeek && i <= thisWeek + count && r.some((d) => d != null)) return [{ ...weekRow(r, day, 2), when: monthOnly } as WidgetElement];
    return [];
  });

  const small: WidgetElement = {
    type: "vstack", padding: 10, spacing: 4, cornerRadius: 12,
    background: { light: "#ffffff", dark: "#0f172a" },
    children: [
      title(15),
      smallCaption,
      { ...weekdayHeader, children: (weekdayHeader.children ?? []).map((c) => ({ ...c, children: (c.children ?? []).map((t) => ({ ...t, content: String(t.content).slice(0, 1) })) })) } as WidgetElement,
      ...compact(1),
    ],
  };

  const medium: WidgetElement = {
    type: "vstack", padding: 12, spacing: 4, cornerRadius: 12,
    background: { light: "#ffffff", dark: "#0f172a" },
    children: [
      title(16),
      weekdayHeader,
      ...compact(2),
    ],
  };

  const large: WidgetElement = {
    type: "vstack", padding: 14, spacing: 6, cornerRadius: 12,
    background: { light: "#ffffff", dark: "#0f172a" },
    children: [
      title(20),
      weekdayHeader,
      ...rows,
      { type: "button", label: "Add Event", action: "add_event",
        backgroundColor: { light: "#e11d48", dark: "#be123c" }, color: { light: "#ffffff", dark: "#ffffff" }, fontSize: 12, cornerRadius: 6, textAlignment: "center" },
    ],
  };

  return { small, medium, large };
}

/** Today plus tomorrow as a timeline entry at local midnight: the highlight (and the
 *  month on the 1st) moves on the device without the app. */
function buildCalendarConfig(): WidgetConfig {
  const now = new Date();
  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  return { state: { cal_w: false }, ...layouts(now), entries: [{ at: midnight.getTime(), ...layouts(midnight) }] };
}

export const calendar: PresetDef = {
  icon: "\u{1F4C5}",
  name: "Calendar",
  config: buildCalendarConfig(),
  builder: buildCalendarConfig,
  intervalMs: 60000,
  onAction(action, _payload, log) {
    if (action === "add_event") {
      log("New event dialog opened");
    }
  },
};

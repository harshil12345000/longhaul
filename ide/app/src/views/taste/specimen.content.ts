// What the style specimen shows. The real app keeps the neutral sample shop page; the browser demo (never the
// real app) shows the Today page of the made up Tideline habit app. Erasable TypeScript only.

export interface SpecimenRow { name: string; note: string; pill: string; value: string; }
export interface SpecimenContent {
  /** Short address shown above the live preview, for example "shop / cart". */
  where: string;
  logo: string;
  nav: [string, string, string];
  title: string;
  lede: string;
  rows: [SpecimenRow, SpecimenRow, SpecimenRow];
  summary: { title: string; lines: [string, string][]; field: string; primary: string; secondary: string; toggle: string };
}

/** The neutral sample page (a small shop cart). Contains no project or person data. */
export const SAMPLE_SHOP: SpecimenContent = {
  where: "sample shop / cart",
  logo: "sample shop",
  nav: ["Shop", "Journal", "Cart (3)"],
  title: "Your cart",
  lede: "Three items, ready to ship in two days. Returns are free for thirty days, and we email you the tracking link the moment your parcel leaves.",
  rows: [
    { name: "Linen tote", note: "Natural, one size", pill: "− 1 +", value: "$48.00" },
    { name: "Field notebook", note: "Dot grid, A5", pill: "− 1 +", value: "$12.00" },
    { name: "Brass pen clip", note: "Pack of two", pill: "− 1 +", value: "$9.00" },
  ],
  summary: {
    title: "Order summary", lines: [["Subtotal", "$69.00"], ["Shipping", "Free"], ["Total", "$69.00"]],
    field: "Discount code", primary: "Check out", secondary: "Keep shopping", toggle: "Gift wrap",
  },
};

/** The demo page: the Today page of the made up Tideline habit app. Made up data only. */
export const DEMO_TODAY: SpecimenContent = {
  where: "tideline / today",
  logo: "tideline",
  nav: ["Habits", "Weekly", "Today (3)"],
  title: "Today",
  lede: "Three habits today. Your streaks count in your own local day, so a late check-in or a long flight never breaks them.",
  rows: [
    { name: "Drink water", note: "12 day streak", pill: "Done", value: "08:00" },
    { name: "Read 10 pages", note: "4 day streak", pill: "Due", value: "21:00" },
    { name: "Walk after lunch", note: "Rest day used", pill: "Rest", value: "13:00" },
  ],
  summary: {
    title: "This week", lines: [["Check-ins", "18"], ["Rest days", "1"], ["Longest streak", "12 days"]],
    field: "Search habits", primary: "Check in for today", secondary: "See the weekly summary", toggle: "Only today",
  },
};

export function specimenContent(inApp: boolean): SpecimenContent {
  return inApp ? SAMPLE_SHOP : DEMO_TODAY;
}

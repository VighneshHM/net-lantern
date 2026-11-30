// Phrases the landing page must never contain (lower-cased text). The true phrases "no admin rights
// needed" and "neither needs admin rights" are deliberately not matched by any of these.
export const BANNED = [
  "open source",
  "requires admin",
  "needs admin rights to",
  "deep scan needs admin",
  "scan needs admin rights.",
  "raw packets",
  "packet driver",
  "traceroute",
  "open the dashboard",
  "snmp",
  "phone app",
  "scan --quick",
];

export function findBannedClaims(lowerText) {
  return BANNED.filter((p) => lowerText.includes(p));
}

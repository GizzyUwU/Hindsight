// Countries and time zones for Settings > Profile. Names come from the system (Intl), so they
// need no table of their own; only the list of ISO 3166-1 alpha-2 codes lives here.

const CODES =
  'AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU ID IE IL IM IN IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE RO RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU WF WS YE YT ZA ZM ZW'.split(
    ' '
  );

export interface Country {
  code: string;
  name: string;
}

let countryList: Country[] | null = null;

/** Every country, by its English name. */
export function countries(): Country[] {
  if (countryList) return countryList;
  const names = new Intl.DisplayNames(['en'], { type: 'region' });
  countryList = CODES.map((code) => ({ code, name: names.of(code) ?? code })).sort((a, b) =>
    a.name.localeCompare(b.name, 'en')
  );
  return countryList;
}

export function countryName(code: string | null | undefined): string | null {
  if (!code) return null;
  try {
    return new Intl.DisplayNames(['en'], { type: 'region' }).of(code) ?? code;
  } catch {
    return code;
  }
}

/** This computer's zone, like `Europe/Warsaw`. */
export const localZone = (): string => Intl.DateTimeFormat().resolvedOptions().timeZone;

export interface ZoneGroup {
  region: string;
  zones: { id: string; label: string }[];
}

/** `GMT+1` for a zone, now. */
function offset(zone: string, at: Date): string {
  try {
    const part = new Intl.DateTimeFormat('en-GB', { timeZone: zone, timeZoneName: 'shortOffset' })
      .formatToParts(at)
      .find((p) => p.type === 'timeZoneName');
    return part?.value ?? '';
  } catch {
    return '';
  }
}

let zoneGroups: ZoneGroup[] | null = null;

/** Every zone the system knows, grouped by region: `Warsaw (GMT+1)` under Europe. */
export function zones(): ZoneGroup[] {
  if (zoneGroups) return zoneGroups;
  const at = new Date();
  const all: string[] =
    typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : [localZone()];
  const groups = new Map<string, ZoneGroup['zones']>();
  for (const id of all) {
    const slash = id.indexOf('/');
    const region = slash > 0 ? id.slice(0, slash) : 'Other';
    const place = (slash > 0 ? id.slice(slash + 1) : id).replaceAll('_', ' ').replaceAll('/', ', ');
    const list = groups.get(region) ?? [];
    list.push({ id, label: `${place} (${offset(id, at)})` });
    groups.set(region, list);
  }
  zoneGroups = [...groups.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([region, list]) => ({ region, zones: list }));
  return zoneGroups;
}

/** `Warsaw` for `Europe/Warsaw`. */
export const zoneCity = (zone: string): string =>
  (zone.split('/').pop() ?? zone).replaceAll('_', ' ');

/** The time now in `zone`, in the user's clock style. */
export function timeIn(zone: string, at = new Date()): string {
  try {
    return at.toLocaleTimeString(undefined, { timeZone: zone, hour: 'numeric', minute: '2-digit' });
  } catch {
    return '';
  }
}

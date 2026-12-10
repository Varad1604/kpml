import type { ApiError } from '../api/errors';

/**
 * Round 10 R10-1: Indian vehicle number format. The server decides (it checks the normalised
 * plate: standard MH20AB1234 = state code + 2-digit RTO + 1-3 letters + 4 digits, or BH series
 * 22BH1234AB); the screens only show the hint and the server's refusal.
 */
const indianStates = new Set('AN AP AR AS BR CG CH CT DD DL DN GA GJ HP HR JH JK KA KL LA LD MH ML MN MP MZ NL OD OR PB PY RJ SK TG TN TR TS UK UP WB'.split(' '));

export function normalizePlate(value: string): string {
  const key = value.toUpperCase().replace(/[\s-]+/g, '');
  return key.startsWith('IND') && validIndianPlateKey(key.slice(3)) ? key.slice(3) : key;
}

function validIndianPlateKey(key: string): boolean {
  return /^[0-9]{2}BH[0-9]{4}[A-Z]{1,2}$/.test(key)
    || (indianStates.has(key.slice(0, 2)) && /^[A-Z]{2}[0-9]{2}[A-Z]{1,3}[0-9]{4}$/.test(key));
}

export function isIndianPlate(value: string): boolean {
  return validIndianPlateKey(normalizePlate(value));
}

export const PLATE_FORMAT_HINT = 'Indian format, for example MH20AB1234 or BH series 22BH1234AB.';
export const PLATE_FORMAT_OTHERS = 'If the number really is different (army, temporary or foreign plate), ask the Gate Operator + Document Authority to accept it with a reason.';

/** The server refused the vehicle number's format (422 VEHICLE_NUMBER_FORMAT). */
export function isPlateFormatRefusal(error: ApiError | null | undefined): boolean {
  return !!error && ['INVALID_PLATE', 'VEHICLE_NUMBER_FORMAT'].includes(String(error.meta.serverCode));
}

/** Refused, and this user may accept the plate with a supervisor reason. */
export function plateFormatOverridable(error: ApiError | null | undefined): boolean {
  return isPlateFormatRefusal(error) && error!.meta.canOverride === true;
}

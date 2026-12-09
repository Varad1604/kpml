import type { ApiError } from '../api/errors';

/**
 * Round 10 R10-1: Indian vehicle number format. The server decides (it checks the normalised
 * plate: standard MH20AB1234 = state code + 2-digit RTO + 1-3 letters + 4 digits, or BH series
 * 22BH1234AB); the screens only show the hint and the server's refusal.
 */
export const PLATE_FORMAT_HINT = 'Indian format, for example MH20AB1234 or BH series 22BH1234AB.';
export const PLATE_FORMAT_OTHERS = 'If the number really is different (army, temporary or foreign plate), ask the Gate Operator + Document Authority to accept it with a reason.';

/** The server refused the vehicle number's format (422 VEHICLE_NUMBER_FORMAT). */
export function isPlateFormatRefusal(error: ApiError | null | undefined): boolean {
  return !!error && error.meta.serverCode === 'VEHICLE_NUMBER_FORMAT';
}

/** Refused, and this user may accept the plate with a supervisor reason. */
export function plateFormatOverridable(error: ApiError | null | undefined): boolean {
  return isPlateFormatRefusal(error) && error!.meta.canOverride === true;
}

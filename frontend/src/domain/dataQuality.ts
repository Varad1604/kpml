import type { ReceivingVisit } from './types';

export function displayValue(value: string | null | undefined): string {
  return value?.trim() || 'Not recorded';
}

export function dataQualityWarnings(visit: ReceivingVisit): string[] {
  if (visit.createdBy !== 'erp_automation') return [];

  const warnings: string[] = [];
  const supplier = visit.supplierDisplayName.trim();
  const material = visit.materialDisplayName.trim();
  if (/^[A-Z]{2}\d{2,}$/.test(supplier) && (!material || !visit.grossWeight)) {
    warnings.push('Supplier code is missing material or loaded weight.');
  }
  if (/[`~]+$/.test(material)) warnings.push('Material has trailing characters.');
  if (/^BY\s+HAND$/i.test(visit.vehicleNumber.trim())) warnings.push('Vehicle is recorded as BY HAND.');
  if (!visit.arrivedAt) warnings.push('Arrival time is missing.');
  return warnings;
}

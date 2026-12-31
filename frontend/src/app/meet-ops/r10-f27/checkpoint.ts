export function auditPrecondition(current: string, initialize: boolean) {
  const normalized = current.trim().toLowerCase();
  if (initialize && normalized === '') return '0'.repeat(64);
  if (!initialize && /^[a-f0-9]{64}$/.test(normalized) && normalized !== '0'.repeat(64)) return normalized;
  throw new Error('Supply the current tenant audit digest or explicitly initialize a new chain.');
}

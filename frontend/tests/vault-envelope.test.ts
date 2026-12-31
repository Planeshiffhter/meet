import { expect, test } from 'bun:test';
import { openEnvelope, seal } from '../src/app/meet-ops/r10-f18/envelope';

test('only the correct key, workspace and room open the sealed payload', async () => {
  const key = '9c'.repeat(32);
  const canary = 'vault plaintext 🗝';
  const first = await seal('red', 'board', key, canary);
  const second = await seal('red', 'board', key, canary);
  expect(first.sealed_envelope_aes256_gcm).not.toBe(second.sealed_envelope_aes256_gcm);
  expect(JSON.stringify(first)).not.toContain(canary);
  expect(JSON.stringify(first)).not.toContain(key);
  expect(await openEnvelope('red', key, JSON.parse(JSON.stringify(first)))).toBe(canary);
  await expect(openEnvelope('blue', key, first)).rejects.toThrow();
  await expect(openEnvelope('red', key, { ...first, vault_scope: 'other' })).rejects.toThrow();
  await expect(openEnvelope('red', '7a'.repeat(32), first)).rejects.toThrow();
  const token = first.sealed_envelope_aes256_gcm;
  const changed = (token[0] === 'A' ? 'B' : 'A') + token.slice(1);
  await expect(openEnvelope('red', key, { ...first, sealed_envelope_aes256_gcm: changed })).rejects.toThrow();
});

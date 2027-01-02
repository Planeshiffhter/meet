import { expect, test } from 'bun:test';
import {
  migrateEnvelope,
  openEnvelope,
  protectRoomKey,
  recoverRoomKey,
  seal,
} from '../src/app/meet-ops/r10-f18/envelope';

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

test('opens the same sealed wire fixture as the mounted Rust service', async () => {
  const fixture = await Bun.file(
    new URL('../../core/features/r10-f18/tests/fixtures/browser.json', import.meta.url),
  ).json();
  const key = '9c'.repeat(32);
  const generated = await seal('tenant-alpha', fixture.vault_scope, key, 'fixture');
  fixture.client_key_commitment_sha256 = generated.client_key_commitment_sha256;
  expect(await openEnvelope('tenant-alpha', '9c'.repeat(32), fixture)).toBe('interoperable vault fixture');
});

test('a maximum-size encrypted update fits the service request limit', async () => {
  const text = '€'.repeat(16_000);
  const scope = 'a'.repeat(128);
  const key = 'ab'.repeat(32);
  const payload = await seal('red', scope, key, text);
  const body = JSON.stringify({ expected_version: Number.MAX_SAFE_INTEGER, payload });
  expect(new TextEncoder().encode(body).byteLength).toBeLessThanOrEqual(65536);
  await expect(seal('red', scope, key, text + 'x')).rejects.toThrow();
});

test('offline recovery requires the independent code, original room and intact packet', async () => {
  const raw = '2b'.repeat(32);
  const first = await protectRoomKey('tenant', 'red', raw);
  const second = await protectRoomKey('tenant', 'red', raw);
  expect(first.code).not.toEqual(second.code);
  expect(first.packet).not.toContain(raw);
  expect(first.packet).not.toContain(first.code);
  expect(await recoverRoomKey('tenant', 'red', first.code, first.packet)).toBe(raw);
  const altered = (first.packet[0] === '0' ? '1' : '0') + first.packet.slice(1);
  await expect(recoverRoomKey('other', 'red', first.code, first.packet)).rejects.toThrow();
  await expect(recoverRoomKey('tenant', 'blue', first.code, first.packet)).rejects.toThrow();
  await expect(recoverRoomKey('tenant', 'red', second.code, first.packet)).rejects.toThrow();
  await expect(recoverRoomKey('tenant', 'red', first.code, altered)).rejects.toThrow();
});

test('a recovered key moves ciphertext to a replacement room without giving the old key access', async () => {
  const raw = '18'.repeat(32);
  const fresh = 'a7'.repeat(32);
  const { packet, code } = await protectRoomKey('tenant', 'old', raw);
  const old = await seal('tenant', 'old', raw, 'sensitive');
  const restored = await recoverRoomKey('tenant', 'old', code, packet);
  const next = await migrateEnvelope('tenant', old, restored, 'new', fresh);
  expect(JSON.stringify(next)).not.toContain('sensitive');
  expect(await openEnvelope('tenant', fresh, next)).toBe('sensitive');
  await expect(openEnvelope('tenant', restored, next)).rejects.toThrow();
  await expect(migrateEnvelope('tenant', old, restored, 'old', fresh)).rejects.toThrow();
  await expect(migrateEnvelope('tenant', old, restored, 'new', restored)).rejects.toThrow();
});

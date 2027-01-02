import { expect, test } from 'bun:test';
import { createHash } from 'node:crypto';
import { artifactDigest } from '../src/app/meet-ops/r10-f32/digest';

test('pins the validated binary and rejects a truncated WASM file', async () => {
  const bytes = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]);
  const actual = await artifactDigest(new File([bytes], 'module.wasm'));
  expect(actual).toBe(createHash('sha256').update(bytes).digest('hex'));
  await expect(artifactDigest(new File([bytes.slice(0, 7)], 'bad.wasm'))).rejects.toThrow();
  await expect(artifactDigest(new File([], 'empty.wasm'))).rejects.toThrow();
});

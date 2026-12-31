import { expect, test } from 'bun:test';
import { createHash } from 'node:crypto';
import { artifactDigest } from '../src/app/meet-ops/r10-f31/digest';

test('hashes exact OCI manifest bytes and rejects unpinned layers', async () => {
  const digest = `sha256:${'a'.repeat(64)}`;
  const body = JSON.stringify({ schemaVersion: 2, config: { digest }, layers: [{ digest }] });
  for (const raw of [body, body + '\n']) {
    const actual = await artifactDigest(new File([raw], 'image.json'));
    expect(actual).toBe(createHash('sha256').update(raw).digest('hex'));
  }
  const unpinned = JSON.stringify({ schemaVersion: 2, config: { digest }, layers: [{ digest: 'latest' }] });
  await expect(artifactDigest(new File([unpinned], 'bad.json'))).rejects.toThrow();
  await expect(artifactDigest(new File(['{}'], 'bad.json'))).rejects.toThrow();
});

import { expect, test } from 'bun:test';
import { measuredProfile } from '../src/app/meet-ops/r10-f41/measurement';

test('only finite aggregate measurements can be submitted', () => {
  const profile = {
    sample_rate_hz: 48_000,
    erle_db: 51.02,
    frame_latency_ms: 2.33,
    clock_drift_ppm: 5,
    double_talk_guard_enabled: true,
  };
  expect(measuredProfile({ ...profile, pcm: [1, 2], transcript: 'private' })).toEqual(profile);
  for (const invalid of [
    { erle_db: Number.NaN },
    { frame_latency_ms: 0 },
    { frame_latency_ms: Number.POSITIVE_INFINITY },
    { clock_drift_ppm: 501 },
    { clock_drift_ppm: -0.25 },
    { sample_rate_hz: 16_000 },
    { double_talk_guard_enabled: 'yes' },
  ]) {
    expect(() => measuredProfile({ ...profile, ...invalid })).toThrow();
  }
  expect(() => measuredProfile(null)).toThrow();
});

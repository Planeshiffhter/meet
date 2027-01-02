export type Measurement = {
  sample_rate_hz: number;
  erle_db: number;
  frame_latency_ms: number;
  clock_drift_ppm: number;
  double_talk_guard_enabled: boolean;
};

export function measuredProfile(input: unknown): Measurement {
  if (!input || typeof input !== 'object') throw new Error('Missing measurement.');
  const { sample_rate_hz, erle_db, frame_latency_ms, clock_drift_ppm, double_talk_guard_enabled } =
    input as Measurement;
  if (
    sample_rate_hz !== 48_000 ||
    !Number.isFinite(erle_db) ||
    erle_db < 0 ||
    !Number.isFinite(frame_latency_ms) ||
    frame_latency_ms <= 0 ||
    !Number.isInteger(clock_drift_ppm) ||
    Math.abs(clock_drift_ppm) > 500 ||
    typeof double_talk_guard_enabled !== 'boolean'
  ) {
    throw new Error('Invalid echo measurement.');
  }
  return { sample_rate_hz, erle_db, frame_latency_ms, clock_drift_ppm, double_talk_guard_enabled };
}

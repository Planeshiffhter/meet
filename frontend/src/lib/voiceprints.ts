export interface VoiceprintStatus {
  enabled: boolean;
  modelInstalled: boolean;
  consent: string;
  consentVersion: number;
  batchSize: number;
}

export interface VoiceProfile {
  id: string;
  name: string;
}

export interface VoiceprintMatchBatch {
  suggestions: { segmentId: string; name: string }[];
  analyzed: number;
}

export const VOICEPRINTS_CHANGED = 'voiceprints-changed';

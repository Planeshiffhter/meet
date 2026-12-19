#!/usr/bin/env bash
# Only synthetic clips are used. A pre-verified local model cache is optional.
set -euo pipefail
test_dir="$(mktemp -d)"
trap 'rm -rf -- "$test_dir"' EXIT
fetch_model() {
  local url=$1 file=${1##*/}
  if [[ -n "${MEET_VOICEPRINT_TEST_DIR:-}" ]]; then
    cp "$MEET_VOICEPRINT_TEST_DIR/$file" "$test_dir/$file"
  else
    curl --fail --location --silent --show-error --retry 3 "$url" -o "$test_dir/$file"
  fi
}
fetch_model https://raw.githubusercontent.com/calebtt/MinimalDiarization/748ba57302a8c12557f412e6b9d24c36ef501442/MinimalDiarization/ecapa_tdnn.onnx
fetch_model https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34.onnx
for stem in speaker-a-first speaker-a-second speaker-b; do
  gzip -dc "frontend/src-tauri/tests/fixtures/voiceprints/$stem.f32.gz" > "$test_dir/$stem.f32"
done
(
  cd "$test_dir"
  sha256sum --check <<'CHECKSUMS'
31211c28ffc0b008c6a5117c2014e26353b32e26522c5d3414645933869310d4  ecapa_tdnn.onnx
6928c40c3b5c695352998c261cb6f2250c4e52a991e324c0f63c2e10fe7c31f8  wespeaker_en_voxceleb_resnet34.onnx
dc2cdd63ae4bc7a700df1235e89bb9be64857fedb947ceb08e5d80e66cfa8106  speaker-a-first.f32
5574830d8b5cd0303eb131c8baff748b4cb4854d74318af96c44f5502f1e4936  speaker-a-second.f32
953646bb0705ae17156c824cd032104feb7577136537f5d523c51111efe71589  speaker-b.f32
CHECKSUMS
)
export MEET_VOICEPRINT_TEST_DIR="$test_dir"
cargo test --locked -p meetily --lib --features voiceprints-model-tests voiceprints:: -- --nocapture --test-threads=1 2>&1 | tee "$test_dir/tests.log"
grep -Eq 'test result: ok\. (9|[1-9][0-9]+) passed; 0 failed; 0 ignored;' "$test_dir/tests.log"
grep -Fq '::pinned_model_matches_a_returning_synthetic_voice_and_rejects_another ...' "$test_dir/tests.log"
grep -Fq '::a_late_enable_cannot_recreate_a_revoked_vault ... ok' "$test_dir/tests.log"

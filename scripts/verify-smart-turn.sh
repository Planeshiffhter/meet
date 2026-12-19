#!/usr/bin/env bash
# Run from the repository root. An existing verified model may be supplied offline.
set -euo pipefail
test_dir="$(mktemp -d)"
trap 'rm -rf -- "$test_dir"' EXIT
file=smart-turn-v3.2-cpu.onnx
if [[ -n "${MEET_TURN_TEST_DIR:-}" ]]; then
  cp "$MEET_TURN_TEST_DIR/$file" "$test_dir/$file"
else
  curl --fail --location --silent --show-error --retry 3 \
    "https://raw.githubusercontent.com/pipecat-ai/pipecat/8ffe55125d16cd5260fb4decd8cab3857f5b2879/src/pipecat/audio/turn/smart_turn/data/$file" \
    -o "$test_dir/$file"
fi
for stem in finished unfinished; do
  gzip -dc "frontend/src-tauri/tests/fixtures/smart-turn/$stem.f32.gz" > "$test_dir/$stem.f32"
done
(
  cd "$test_dir"
  sha256sum --check <<'CHECKSUMS'
2bb026316b14a660486a75b1733cd3fbab8c2fd0314dc9af7be49f8cca967e4f  smart-turn-v3.2-cpu.onnx
10c10dc07241b24652845cc6bcd30f979a0c38f848a588e1abcbaa9bd69a1ab3  finished.f32
b14eacb13e17c0c20589fc4a67e2857ac744d560dbdd6466f7742e567dfbea33  unfinished.f32
CHECKSUMS
)
export MEET_TURN_TEST_DIR="$test_dir"
cargo test --locked -p meetily --lib --features smart-turn-model-tests audio::turn_detection:: -- --nocapture --test-threads=1 2>&1 | tee "$test_dir/tests.log"
grep -Eq 'test result: ok\. [1-9][0-9]+ passed; 0 failed; 0 ignored;' "$test_dir/tests.log"
required_cases=(
  single_worker_preserves_silero_decisions_across_speech_and_silence
  pinned_model_identifies_completed_and_unfinished_synthetic_speech
  silero_and_smart_turn_distinguish_a_completed_turn_from_a_hesitation
  a_scored_voice_tail_still_requires_two_quiet_frames_and_no_veto
)
for test_name in "${required_cases[@]}"; do
  grep -Fq "::$test_name ..." "$test_dir/tests.log"
done

bash scripts/verify-silero.sh
